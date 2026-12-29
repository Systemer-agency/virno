// node render.js FROM TO OUT.mp4 : draws frames [FROM,TO) of the film at 30 fps and encodes them without visible loss
const {chromium}=require('playwright'),{spawn}=require('child_process');
const PORT=process.env.PORT||8123;
(async()=>{const [,,a,b,out]=process.argv;const br=await chromium.launch();const p=await br.newPage({viewport:{width:1920,height:1080}});
p.on('pageerror',e=>{console.error(e.message);process.exit(1)});
await p.goto('http://127.0.0.1:'+PORT+'/docs/presentation-video/stage.html');await p.evaluate(()=>window.ready);
const ff=spawn('ffmpeg',['-loglevel','error','-y','-f','image2pipe','-framerate','30','-c:v','png','-i','-','-vf','scale=out_color_matrix=bt709:out_range=tv,format=yuv420p','-c:v','libx264','-preset','veryfast','-crf','8','-colorspace','bt709','-color_primaries','bt709','-color_trc','bt709',out],{stdio:['pipe','inherit','inherit']});
const cdp=await p.context().newCDPSession(p);
for(let i=+a;i<+b;i++){await p.evaluate(t=>window.seek(t),i/30);const {data}=await cdp.send('Page.captureScreenshot',{format:'png',optimizeForSpeed:true});
 if(!ff.stdin.write(Buffer.from(data,'base64')))await new Promise(r=>ff.stdin.once('drain',r))}
ff.stdin.end();await new Promise(r=>ff.on('close',r));await br.close();console.log('done',a,b)})();
