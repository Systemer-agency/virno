"""The plan of the film: ties the words of the voice to the script and gives every picture, caption and camera move its time."""
import json,re,difflib
script=json.load(open("script.json"))
W=[w for w in json.load(open("audio/voice.words.json"))["words"] if re.search(r"\w",w["word"])]
norm=lambda s:re.sub(r"[^\w]","",s.lower().replace("’","").replace("'",""))
S=[]  # (scene index, char index, word)
for si,(k,t) in enumerate(script):
    for m in re.finditer(r"[\w’'\-]+",t):
        if re.search(r"\w",m[0]): S.append([si,m.start(),m[0],None,None])
sm=difflib.SequenceMatcher(a=[norm(x[2]) for x in S],b=[norm(w["word"]) for w in W],autojunk=False)
for tag,i1,i2,j1,j2 in sm.get_opcodes():
    if tag=="equal":
        for i,j in zip(range(i1,i2),range(j1,j2)): S[i][3],S[i][4]=W[j]["start"],W[j]["end"]
    elif j2>j1 and i2>i1:
        a,b=W[j1]["start"],W[j2-1]["end"];n=i2-i1;print("approx:",[x[2] for x in S[i1:i2]],[w["word"] for w in W[j1:j2]])
        for q,i in enumerate(range(i1,i2)): S[i][3],S[i][4]=a+(b-a)*q/n,a+(b-a)*(q+1)/n
assert all(x[3] is not None for x in S),[x for x in S if x[3] is None]
cfg=json.load(open("timing.json"))
t=0;scenes=[];pieces=[]
for si,(k,text) in enumerate(script):
    w=[x for x in S if x[0]==si];a,b=w[0][3],w[-1][4]
    c=cfg.get(k,{});lead,tail=c.get("lead",.45),c.get("tail",.55)
    # a pause added inside the scene, before a phrase: {"phrase": seconds}
    gaps=sorted((text.index(p),g) for p,g in c.get("gaps",{}).items())
    off=t+lead-a;words=[];cur=a-.06;seg_off=off
    for q,x in enumerate(w):
        while gaps and x[1]>=gaps[0][0]:
            cut=(w[q-1][4]+x[3])/2;pieces.append((cur,cut,cur+seg_off));cur=cut;seg_off+=gaps.pop(0)[1]
        words.append({"i":x[1],"w":x[2],"t":round(x[3]+seg_off,3),"e":round(x[4]+seg_off,3)})
    pieces.append((cur,b+.18,cur+seg_off))
    end=words[-1]["e"]+tail
    scenes.append({"id":k,"start":round(t,3),"end":round(end,3),"vo":[words[0]["t"],words[-1]["e"]],"text":text,"words":words});t=end
D={"scenes":scenes,"dur":round(t,3)}
D.update(json.load(open("film.json")))
sc={s["id"]:s for s in scenes}
def when(sid,v):
    if isinstance(v,(int,float)): return sc[sid]["start"]+v
    m=re.match(r"^(.*?)([+-]\d+(?:\.\d+)?)?$",v);p,o=m[1],float(m[2] or 0)
    if p=="end": return sc[sid]["end"]+o
    i=sc[sid]["text"].index(p);return next(w["t"] for w in sc[sid]["words"] if w["i"]>=i)+o
for s in D["steps"]:
    for f in ("done","undo","redo"):
        if f in s: s[f]=when(s["id"],s[f])
for k,c in D["captions"].items():
    if "alt" in c: c["alt"]["at"]=when(k,c["alt"]["at"])
D["tiles"]={"t":when("owner",D["tiles"])}
D["cams"]={k:[dict(c,t=when(k,c["t"])) for c in v] for k,v in D["cams"].items()}
# shots: film.json gives, for a scene, ranges of the recorded steps and the time each begins
shots={};steps=json.load(open("shots/steps.json"))
for k,items in D["shots"].items():
    out=[]
    for it in items:
        ev=steps[it["from"]][slice(*it.get("range",[None,None]))]
        t0=when(k,it["t"]);step=it.get("step",.12)
        for q,e in enumerate(ev):
            out.append({"img":e["img"],"cur":None if it.get("nocur") else it.get("cur",e["cur"]),"act":e.get("act") if q or "act" not in it else it["act"],"t":round(t0+q*step,3),**({"f":it["f"]} if "f" in it else {})})
    out.sort(key=lambda e:e["t"]);shots[k]=out
D["shots"]=shots
D["pieces"]=[[round(x,3) for x in p] for p in pieces]
open("data.js","w").write("window.DATA="+json.dumps(D,ensure_ascii=False)+";")
json.dump(D,open("data.json","w"),ensure_ascii=False)
for s in scenes: print(f"{s['id']:7}{s['start']:7.2f}{s['end']:8.2f}  vo {s['vo'][0]:.2f}–{s['vo'][1]:.2f}")
print("film",D["dur"])
