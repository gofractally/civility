"""Summarize timings and score checks. Inputs are the synthetic suite only."""
from datetime import datetime,timezone
from pathlib import Path
import hashlib,json,math,statistics,subprocess,sys,shutil
here=Path(__file__).resolve().parent
src,out=map(Path,sys.argv[1:])
cases=(here/'fixtures.txt').read_bytes()
count=len(cases.decode().splitlines())
targets=['chrome','ane','webkit','cpu','node']
if (src/'safety.json').is_file():targets.append('safety')
def read(name):return json.loads((src/(name+'.json')).read_text())
def rounded(n):return round(n,3)
detail={n:read(n) for n in targets}
summary={
    "generated_utc":datetime.now(timezone.utc).isoformat(timespec='seconds'),
    "processor":subprocess.check_output(['sysctl','-n','machdep.cpu.brand_string'],text=True).strip(),
    "os":'macOS '+subprocess.check_output(['sw_vers','-productVersion'],text=True).strip(),
    "fixtures":count,
    "fixture_sha256":hashlib.sha256(cases).hexdigest(),
    "ane_dispatch":read("ane-dispatch"),
    "results":{}
}
for key in targets:
    report=detail[key]
    assert len(report['scores'])==count
    assert all(len(s)==(16 if key=='safety' else 8) and all(math.isfinite(x) and 0<=x<=1 for x in s) for s in report['scores'])
    rows=report['samples_ms']
    assert len(rows)==4 and all(len(r)==count for r in rows)
    vals=sorted(x for row in rows[1:] for x in row)
    assert all(x>0 and math.isfinite(x) for x in vals)
    summary['results'][key]=dict(runtime=report.get('runtime','Core ML'),
        first_check_ms=rounded(report['load_ms']+rows[0][0]),
        median_ms=rounded(statistics.median(vals)),p95_ms=rounded(vals[math.ceil(.95*len(vals))-1]),
        n=len(vals))
def compare(base,candidate):
    vals=[(x,y) for left,right in zip(detail[base]['scores'],detail[candidate]['scores']) for x,y in zip(left,right)]
    differences=[abs(x-y) for x,y in vals]
    return dict(n_scores=len(vals),mean_absolute_difference=round(statistics.mean(differences),6),
                largest_absolute_difference=round(max(differences),6),
                disagreements_at_half=sum((x>=.5)!=(y>=.5) for x,y in vals))
summary["chrome_vs_ane"]=compare('chrome','ane')
for key in targets:
    if key not in ('ane','safety'):
        summary['results'][key]['ratio_to_ane']=round(summary['results'][key]['median_ms']/summary['results']['ane']['median_ms'],2)
        summary[key+'_vs_ane']=compare(key,'ane')
out.mkdir(exist_ok=True)
(out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
for key in targets+['ane-dispatch']: shutil.copyfile(src/(key+'.json'),out/(key+'.json'))
print(json.dumps(summary,indent=2))
