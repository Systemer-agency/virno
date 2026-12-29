"""Subtitles from the times of the spoken words: at most two lines of 42 characters."""
import json,re
D=json.load(open("data.json"));cues=[]
SHOW=[("трьохсот дев’яноста гривень","390 гривень"),("Перші тридцять днів","Перші 30 днів")]
def show(s):
    for a,b in SHOW: s=s.replace(a,b)
    return re.sub(r"(^|(?<=\. ))Вірно\.","virno.",s)
def wrap(s):
    if len(s)<=42: return s
    sp=[i for i,c in enumerate(s) if c==" " and i<=42 and len(s)-i-1<=42]
    return s if not sp else (lambda i:s[:i]+"\n"+s[i+1:])(min(sp,key=lambda i:abs(i-len(s)/2)-(8 if s[i-1] in ",.:—" else 0)+(12 if len(s[:i].split()[-1])<=2 and s[i-1] not in ",.:—" else 0)))
for sc in D["scenes"]:
    T,W=sc["text"],sc["words"];parts=[];a=0
    for m in re.finditer(r"[.?!](?:\s+|$)",T): parts.append((a,m.end()));a=m.end()
    out=[]
    for a,b in parts:   # a long sentence is cut at a comma or a dash nearest to its middle
        while len(show(T[a:b]).strip())>77:
            c=[m.end() for m in re.finditer(r"[,:—] ",T[a:b])];c=a+min(c,key=lambda x:abs(x-(b-a)/2));out.append((a,c));a=c
        out.append((a,b))
    mer=[]
    for p in out:       # short neighbours share a cue
        if mer and not (sc["id"]=="cta" and T[p[0]:].startswith("Вірно")) and len(show(T[mer[-1][0]:p[1]]).strip())<=64 and T[mer[-1][0]:p[1]].strip()!="" : mer[-1]=(mer[-1][0],p[1])
        else: mer.append(p)
    for a,b in mer:
        w=[x for x in W if a<=x["i"]<b];cues.append([w[0]["t"]-.05,w[-1]["e"]+.25,wrap(show(T[a:b]).strip().rstrip("—").strip())])
for x,y in zip(cues,cues[1:]): x[1]=min(max(x[1],x[0]+1.3),y[0]-.04)
def ts(t,s): return f"{int(t//3600):02}:{int(t//60%60):02}:{int(t%60):02}{s}{int(round(t%1*1000))%1000:03}"
open("virno.uk.srt","w").write("".join(f"{i}\n{ts(a,',')} --> {ts(b,',')}\n{s}\n\n" for i,(a,b,s) in enumerate(cues,1)))
open("virno.uk.vtt","w").write("WEBVTT\n\n"+"".join(f"{ts(a,'.')} --> {ts(b,'.')}\n{s}\n\n" for a,b,s in cues))
for a,b,s in cues: print(f"{a:6.2f} {b-a:4.1f}s {len(s)/(b-a):4.1f}cps",repr(s))
