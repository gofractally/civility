// Core ML and tokenizer backend for Civility. No file paths supplied by apps.
import Foundation
import CoreML
import JavaScriptCore
import CryptoKit

enum CivilityError: Error { case package, tokenizer, prediction, input }

private func checked(_ folder: URL, _ filename: String, _ hash: String) throws -> String {
    let data = try Data(contentsOf: folder.appendingPathComponent(filename))
    guard SHA256.hash(data:data).map({String(format:"%02x", $0)}).joined() == hash,
          let text = String(data:data, encoding:.utf8) else { throw CivilityError.package }
    return text
}

private final class Tokenizers {
    private let encode: JSValue

    init(_ root: URL) throws {
        guard let context = JSContext() else { throw CivilityError.tokenizer }
        // This JSContext has no host callbacks. Only the pinned library is executable.
        let code = try checked(root,"tokenizer.cjs","7fe5ff3bee7daec7f4401f13f222e2d02a3259aa375e56d0ff628e88168dc9c3")
        let bert = try checked(root,"toxic-tokenizer.json","d241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66")
        let koala = try checked(root,"koala-tokenizer.json","02eccb4743ef6eeb5bf1fa77bca58cf5a42094ec91852a767e3825b1617f550b")
        let script = """
        (function(bert, koala) {
          const module = {exports:{}};
          class TextEncoder {
            encode(s) {
              const bytes = unescape(encodeURIComponent(s));
              const out = new Uint8Array(bytes.length);
              for(let i=0;i<bytes.length;i++) out[i]=bytes.charCodeAt(i);
              return out;
            }
          }
          class TextDecoder {decode(){throw Error('No decoding requested');}}
          (function(){\(code)
          })();
          const ts = [bert,koala].map(j=>new module.exports.Tokenizer(JSON.parse(j),{}));
          return function(index, text) {
            const t=ts[index];
            try {return t.encode(text).ids;}
            finally {t.model?.clear_cache?.();}
          };
        })
        """
        guard let factory=context.evaluateScript(script), context.exception == nil,
              let fn=factory.call(withArguments:[bert,koala]), context.exception == nil,
              fn.isObject else { throw CivilityError.tokenizer }
        encode=fn
    }

    func tokens(_ index: Int, _ text: String) throws -> [Int32] {
        guard let response=encode.call(withArguments:[index,text]),
              let ids=response.toArray() as? [NSNumber], ids.count >= 2
        else { throw CivilityError.tokenizer }
        return ids.map(\.int32Value)
    }
}

private final class Classifier {
    let model: MLModel
    let ids: MLMultiArray
    let mask: MLMultiArray
    let features: MLDictionaryFeatureProvider
    let labels: Int

    init(_ root: URL, _ name: String, _ labels: Int, _ units: MLComputeUnits) throws {
        let configuration=MLModelConfiguration()
        configuration.computeUnits=units
        model=try MLModel(contentsOf:root.appendingPathComponent(name+".mlmodelc"),
                          configuration:configuration)
        self.labels=labels
        ids=try MLMultiArray(shape:[1,128],dataType:.int32)
        mask=try MLMultiArray(shape:[1,128],dataType:.int32)
        guard ids.strides.last?.intValue==1,mask.strides.last?.intValue==1 else { throw CivilityError.prediction }
        features=try MLDictionaryFeatureProvider(dictionary:["ids":MLFeatureValue(multiArray:ids),
                                                            "mask":MLFeatureValue(multiArray:mask)])
    }

    func infer(_ tokens: [Int32]) throws -> [[Double]] {
        let input=ids.dataPointer.assumingMemoryBound(to:Int32.self)
        let active=mask.dataPointer.assumingMemoryBound(to:Int32.self)
        defer { memset(input,0,512); memset(active,0,512) }
        var result=[[Double]]()
        var pos=1
        while true {
            let end=min(pos+126,tokens.count-1)
            let n=end-pos
            input[0]=tokens[0]
            for i in 0..<n { input[i+1]=tokens[pos+i] }
            input[n+1]=tokens[tokens.count-1]
            for i in 0..<128 {
                active[i]=(i<n+2) ? 1 : 0
                if i>=n+2 { input[i]=0 }
            }
            try autoreleasepool {
                let response=try model.prediction(from:features)
                guard let output=response.featureValue(for:"logits")?.multiArrayValue,
                      output.count==labels else {throw CivilityError.prediction}
                let values=(0..<labels).map{output[$0].doubleValue}
                guard values.allSatisfy(\.isFinite) else {throw CivilityError.prediction}
                result.append(values)
            }
            if end==tokens.count-1 {break}
            pos+=110
        }
        return result
    }
}

final class CivilityScanner {
    private let toxic: Classifier
    private let koala: Classifier
    private let tokenizer: Tokenizers
    private let lock=NSLock()

    init(_ root: URL, units: MLComputeUnits = .cpuAndNeuralEngine) throws {
        tokenizer=try Tokenizers(root)
        toxic=try Classifier(root,"Toxic",6,units)
        koala=try Classifier(root,"Koala",9,units)
    }

    func scores(_ text: String) throws -> [Double] {
        guard !text.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty,
              text.utf8.count<=16384 else {throw CivilityError.input}
        lock.lock()
        defer {lock.unlock()}
        var result=[Double](repeating:0,count:8)
        func accumulate(_ values:[Double]) {
            for i in 0..<8 {result[i]=min(1,max(result[i],values[i]))}
        }
        for logits in try toxic.infer(tokenizer.tokens(0,text)) {
            let x=logits.map{1.0/(1.0+exp(-$0))}
            accumulate([x[2],x[4],x[3],x[5],0,0,max(x[0],x[1]),0])
        }
        for logits in try koala.infer(tokenizer.tokens(1,text)) {
            let peak=logits.max()!
            let e=logits.map{exp($0-peak)}
            let total=e.reduce(0,+)
            let x=e.map{$0/total}
            accumulate([0,0,x[1],x[0]+x[1],x[7]+x[8],x[4]+x[5],0,x[2]])
        }
        return result
    }
}

@_cdecl("civility_load")
public func civilityLoad(_ path: UnsafePointer<CChar>?) -> UnsafeMutableRawPointer? {
    autoreleasepool {
        guard let path, let string=String(validatingCString:path),
              let scanner=try? CivilityScanner(URL(fileURLWithPath:string,isDirectory:true))
        else {return nil}
        return Unmanaged.passRetained(scanner).toOpaque()
    }
}

@_cdecl("civility_scan")
public func civilityScan(_ state:UnsafeMutableRawPointer?,_ utf8:UnsafePointer<UInt8>?,
                         _ count:Int,_ out:UnsafeMutablePointer<UInt8>?) -> Int32 {
    autoreleasepool {
        guard let state, let utf8, let out, (1...16384).contains(count),
              let text=String(bytes:UnsafeBufferPointer(start:utf8,count:count),encoding:.utf8)
        else {return 0}
        let scanner=Unmanaged<CivilityScanner>.fromOpaque(state).takeUnretainedValue()
        guard let result=try? scanner.scores(text) else {return 0}
        for i in 0..<8 {out[i]=UInt8((result[i]*255).rounded())}
        return 1
    }
}

@_cdecl("civility_release")
public func civilityRelease(_ state: UnsafeMutableRawPointer?) {
    if let state {Unmanaged<CivilityScanner>.fromOpaque(state).release()}
}
