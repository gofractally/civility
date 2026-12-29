"""Build the two fixed-window Core ML classifiers from the pinned int8 graphs.
The native path dequantizes the same weights, then runs FP16 activations.
"""
import argparse
from pathlib import Path
import hashlib
import math
import numpy as np
import torch
from torch import nn
from torch.nn import functional as F
import onnx
from onnx.numpy_helper import to_array
import coremltools as ct

WINDOW = 128
SHA = {
    "toxic": "6cb1e5e2208afa58e461f070e016bc2cdfe7278327a6df495c92e47bb563d302",
    "koala": "f453d21e8e4dd42acf90bd8cc67e04ca1490b5987279778df65208d05e45f5c1"
}

def load(path, kind):
    with open(path, 'rb') as f:
        if hashlib.file_digest(f,'sha256').hexdigest() != SHA[kind]:
            raise ValueError("Unexpected model bytes")
    g = onnx.load(path).graph
    a = {t.name:torch.tensor(to_array(t),dtype=torch.float32) for t in g.initializer}
    def deq(key):
        stem = key.removesuffix("_quantized")
        return (a[key] - a[stem+"_zero_point"]) * a[stem+"_scale"]
    for n in g.node:
        if n.op_type=='Add' and '/attention/self/Add_' in n.name and n.input[1].startswith('onnx::Add_'):
            sub,name=n.name.rsplit('/',1)
            field={'Add_1':'q_bias','Add_2':'v_bias'}[name]
            a[sub.strip('/').replace('/','.')+'.'+field]=a[n.input[1]]
        if n.op_type == 'MatMulInteger':
            name=n.name.rsplit('/',1)[0].strip('/').replace('/','.')+'.weight'
            a[name]=deq(n.input[1]).T.contiguous()
        if n.op_type=='Gather' and n.input[0].endswith('_quantized'):
            a[n.input[0].removesuffix('_quantized')]=deq(n.input[0])
    return a

def linear(w,name):
    layer=nn.Linear(1,1,bias=False)
    layer.weight=nn.Parameter(w[name+'.weight'],requires_grad=False)
    if name+'.bias' in w: layer.bias=nn.Parameter(w[name+'.bias'],requires_grad=False)
    return layer

def norm(w,name):
    layer=nn.LayerNorm(768,eps=1e-7 if name.startswith('deberta') else 1e-12)
    layer.weight=nn.Parameter(w[name+'.weight'],requires_grad=False)
    layer.bias=nn.Parameter(w[name+'.bias'],requires_grad=False)
    return layer

def heads(x):
    return x.reshape(1,-1,12,64).transpose(1,2)

class Layer(nn.Module):
    def __init__(self,w,base,index):
        super().__init__()
        p=f'{base}.encoder.layer.{index}.'
        q=p+'attention.self.'
        self.relative=base=='deberta'
        if self.relative:
            self.proj=linear(w,q+'in_proj')
            self.register_buffer('bq',w[q+'q_bias'].reshape(1,12,1,64))
            self.register_buffer('bv',w[q+'v_bias'].reshape(1,12,1,64))
            with torch.no_grad():
                pos=w['deberta.encoder.rel_embeddings.weight'][512-WINDOW:512+WINDOW]
                self.register_buffer('pk',heads(linear(w,q+'pos_proj')(pos)).transpose(-1,-2))
                self.register_buffer('pq',heads(linear(w,q+'pos_q_proj')(pos)).transpose(-1,-2)/math.sqrt(192))
        else:
            self.q=linear(w,q+'query')
            self.k=linear(w,q+'key')
            self.v=linear(w,q+'value')
        self.output=linear(w,p+'attention.output.dense')
        self.n1=norm(w,p+'attention.output.LayerNorm')
        self.up=linear(w,p+'intermediate.dense')
        self.down=linear(w,p+'output.dense')
        self.n2=norm(w,p+'output.LayerNorm')

    def forward(self,x,mask,indices):
        if self.relative:
            q,k,v=self.proj(x).reshape(1,WINDOW,12,192).transpose(1,2).chunk(3,-1)
            q=(q+self.bq)/math.sqrt(192)
            v=v+self.bv
            scores=q@k.transpose(-1,-2)
            c2p=torch.gather(q@self.pk,-1,indices[0])
            p2c=torch.gather(k@self.pq,-1,indices[1]).transpose(-1,-2)
            scores=scores+c2p+p2c
        else:
            q,k,v=heads(self.q(x)),heads(self.k(x)),heads(self.v(x))
            scores=(q@k.transpose(-1,-2)) / 8.0
        ctx=(torch.softmax(scores+mask,dim=-1)@v).transpose(1,2).reshape(1,WINDOW,768)
        x=self.n1(self.output(ctx)+x)
        return self.n2(self.down(F.gelu(self.up(x)))+x)

class Encoder(nn.Module):
    def __init__(self,w,base):
        super().__init__()
        p=base+'.embeddings.'
        self.relative=base=='deberta'
        self.embedding=nn.Embedding.from_pretrained(w[p+'word_embeddings.weight'])
        self.norm=norm(w,p+'LayerNorm')
        if not self.relative:
            self.register_buffer('extra',w[p+'position_embeddings.weight'][:WINDOW]+w[p+'token_type_embeddings.weight'][0])
        else:
            r=torch.arange(WINDOW)
            pos=(r[:,None]-r[None,:]).reshape(1,1,WINDOW,WINDOW).expand(1,12,-1,-1)
            self.register_buffer('c2p',(pos+WINDOW).contiguous())
            self.register_buffer('p2c',(WINDOW-pos).contiguous())
        self.layers=nn.ModuleList(Layer(w,base,i) for i in range(12))
        self.pooler=linear(w,'pooler.dense' if self.relative else 'bert.pooler.dense')
        self.classifier=linear(w,'classifier')

    def forward(self,ids,mask):
        x=self.embedding(ids)
        x=self.norm(x) if self.relative else self.norm(x+self.extra)
        indices=(self.c2p,self.p2c) if self.relative else ()
        attention=(mask.float()-1.).reshape(1,1,1,WINDOW)*10000.
        for layer in self.layers: x=layer(x,attention,indices)
        x=self.pooler(x[:,0])
        return self.classifier(F.gelu(x) if self.relative else torch.tanh(x))

def convert(root,kind,output):
    import onnxruntime as ort
    path=root/(kind+'.onnx.bin')
    model=Encoder(load(path,kind),'bert' if kind=='toxic' else 'deberta').eval()
    token=[101,7592,2045,999,102] if kind=='toxic' else [1,31414,89,328,2]
    ids=torch.tensor([token+[0]*(WINDOW-len(token))],dtype=torch.int32)
    mask=(ids!=0).int()
    ref=ort.InferenceSession(str(path),providers=['CPUExecutionProvider'])
    inputs={'input_ids':ids.long().numpy(),'attention_mask':mask.long().numpy(),
            'token_type_ids':np.zeros_like(mask.numpy(),dtype=np.int64)}
    expected=ref.run(None,{k.name:inputs[k.name] for k in ref.get_inputs()})[0]
    with torch.no_grad():
        test=model(ids,mask).numpy()
        print(kind,'probe ONNX',expected,'torch',test,flush=True)
        if np.max(np.abs(test-expected))>1.0: raise ValueError('Unexpected logit divergence')
        traced=torch.jit.trace(model,(ids,mask),check_trace=False)
        cm=ct.convert(traced,convert_to='mlprogram',
            inputs=[ct.TensorType(name=n,shape=(1,WINDOW),dtype=np.int32) for n in ('ids','mask')],
            outputs=[ct.TensorType(name='logits',dtype=np.float32)],
            minimum_deployment_target=ct.target.macOS15,compute_precision=ct.precision.FLOAT16,
            skip_model_load=True)
        cm.save(str(output/(kind.capitalize()+'.mlpackage')))

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('kind',choices=list(SHA))
    args=parser.parse_args()
    torch.set_num_threads(4)
    convert(args.root,args.kind,args.output)

