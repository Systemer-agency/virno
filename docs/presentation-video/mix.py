"""The sound of the film: the voice cut into its scenes, the music under it, and the sounds of keys, clicks and ticks."""
import json,subprocess,sys,numpy as np
SR=48000;D=json.load(open("data.json"));N=int(D["dur"]*SR)
def load(p,ch=2):
    r=subprocess.run(["ffmpeg","-v","error","-i",p,"-f","f32le","-ac",str(ch),"-ar",str(SR),"-"],capture_output=True,check=True).stdout
    a=np.frombuffer(r,np.float32).reshape(-1,ch).astype(np.float64);return a if ch==2 else np.repeat(a,2,1)
def lufs(a):
    r=subprocess.run(["ffmpeg","-hide_banner","-f","f32le","-ac","2","-ar",str(SR),"-i","-","-af","ebur128=peak=true","-f","null","-"],input=a.astype(np.float32).tobytes(),capture_output=True).stderr.decode()
    t=r[r.rindex("Summary:"):];return float(t.split("I:")[1].split()[0]),float(t.split("Peak:")[1].split()[0])
def put(bus,a,t,g=1.):
    i=int(round(t*SR));a=a[max(0,-i):];i=max(i,0);n=min(len(a),len(bus)-i)
    if n>0: bus[i:i+n]+=a[:n]*g
db=lambda x:10**(x/20)
voice=np.zeros((N,2));src=load("audio/voice.mp3",1)
for a,b,t in D["pieces"]:
    s=src[max(0,int(a*SR)):int(b*SR)].copy();f=int(.012*SR);r=np.linspace(0,1,f)[:,None];s[:f]*=r;s[-f:]*=r[::-1];put(voice,s,max(t,t if a>=0 else t-a))
voice*=db(-16.5-lufs(voice)[0])
music=np.zeros((N,2));m=load("audio/music.mp3");end=np.nonzero(np.abs(m).max(1)>db(-50))[0][-1]/SR
start=D["dur"]-.25-end;put(music,m,start);music*=db(-18.5-lufs(m)[0])
# the music gives way to the voice: fast down, slow up
env=np.abs(voice).max(1);k=int(.02*SR);e=np.add.reduceat(env,np.arange(0,N,k))/k;act=(e>db(-42)).astype(float)
g=np.zeros(len(act));x=0.
for i,v in enumerate(act):
    tgt=max(v,act[i:i+10].max());x+=(tgt-x)*(.22 if tgt>x else .035);g[i]=x
duck=np.interp(np.arange(N),np.arange(len(g))*k,g);music*=db(-11.5*duck)[:,None]
f=int(.4*SR);i0=max(0,int(start*SR));music[i0:i0+f]*=np.linspace(0,1,f)[:,None]
sfx=np.zeros((N,2));S={n:load(f"audio/{n}.wav",1) for n in("key","enter","click","tick")};rng=np.random.default_rng(3);log=[]
def snd(n,t,g): put(sfx,S[n],t,db(g+rng.uniform(-1.5,1.5)));log.append((round(t,2),n))
for sh in D["shots"].values():
    for s in sh:
        if s["act"] in("type","key"): snd("key",s["t"],-9)
        elif s["act"]=="enter": snd("enter",s["t"],-7)
        elif s["act"]=="click": snd("click",s["t"]-.04,-8)
sc={s["id"]:s for s in D["scenes"]};snd("tick",sc["brand"]["vo"][0]+.05,-8)
for s in D["steps"]:
    snd("tick",s["done"]+.05,-12)
    if "redo" in s: snd("tick",s["redo"]+.05,-13)
for i in range(4): snd("tick",sc["cta"]["start"]+.95+i*.42,-15)
fl=next(w["t"] for w in sc["cta"]["words"] if w["w"]=="Вірно")-.1;snd("tick",fl+.6,-13)
mix=voice+music+sfx
L,P=lufs(mix);mix*=db(-15-L);peak=np.abs(mix).max();print("before limiter",L,P,"peak",round(20*np.log10(peak),1))
raw=mix.astype(np.float32).tobytes()
subprocess.run(["ffmpeg","-v","error","-y","-f","f32le","-ac","2","-ar",str(SR),"-i","-","-af","alimiter=limit=0.79:attack=3:release=60:level=disabled","-c:a","pcm_s24le","mix.wav"],input=raw,check=True)
print("music from",round(start,2),"| final",lufs(load("mix.wav")));v=lufs(voice)[0];print("voice",v,"music alone",lufs(music)[0],"sounds",len(log));print(sorted(log))
