'use strict';
// The helpers of the film: time, fades, the tick, the window with the pictures of the program.
const $=s=>document.querySelector(s), clamp=(x,a=0,b=1)=>Math.max(a,Math.min(b,x));
// cubic-bezier(.2,.8,.2,1): the curve of the brand
const bez=x=>{x=clamp(x);let lo=0,hi=1,u=x;for(let i=0;i<24;i++){u=(lo+hi)/2;const bx=3*(1-u)*(1-u)*u*.2+3*(1-u)*u*u*.2+u*u*u;if(bx<x)lo=u;else hi=u}return 3*(1-u)*(1-u)*u*.8+3*(1-u)*u*u+u*u*u};
const io=x=>{x=clamp(x);return x<.5?4*x*x*x:1-Math.pow(-2*x+2,3)/2};
const lerp=(a,b,k)=>a+(b-a)*k;
const D=window.DATA, SC=Object.fromEntries(D.scenes.map(s=>[s.id,s]));
// The moment a phrase is said, counted from its place in the text of the scene.
const at=(id,phrase)=>{const s=SC[id];if(phrase==null)return s.vo[0];const i=s.text.indexOf(phrase);if(i<0)throw Error(id+': '+phrase);
  if(s.words){return s.words.find(w=>w.i>=i).t}
  return s.vo[0]+(s.vo[1]-s.vo[0])*i/s.text.length};
const show=(el,o,dy=0)=>{el.style.opacity=o;el.style.visibility=o>0.002?'visible':'hidden';if(dy!==null)el.style.transform=dy?`translateY(${dy}px)`:''};
const fade=(t,a,b,din=.35,dout=.3)=>Math.min(clamp((t-a)/din),clamp((b-t)/dout));
const rise=(el,t,a,d=.45,y=18)=>{const k=bez((t-a)/d);show(el,clamp((t-a)/(d*.7)),(1-k)*y)};
// The tick is written from left to right: a stroke of the shape of the logo opens it.
let uid=0;
const TICK='M0.27 53.2C-0.2 52.53 -0.04 51.63 0.63 51.16L11.84 43.31C12.51 42.84 13.4 43 13.88 43.67L29.52 66.01C42.09 44.26 54.65 22.49 67.21 0.74C67.62 0.03 68.5 -0.21 69.21 0.2L81.06 7.04C81.78 7.45 82.01 8.33 81.6 9.05C65 37.8 48.4 66.55 31.8 95.29C31.28 96.2 30.4 96.24 29.8 95.38L0.27 53.2Z';
const tickSvg=(color,style='')=>{const id='m'+uid++;return `<svg class="tick" viewBox="0 0 81.8 96" style="${style}"><mask id="${id}" maskUnits="userSpaceOnUse" x="-20" y="-20" width="130" height="140"><path d="M-3 41 L30.5 88 L84 -6" stroke="#fff" stroke-width="30" fill="none" pathLength="1" stroke-dasharray="1 2" stroke-dashoffset="1"/></mask><path d="${TICK}" style="fill:${color}" mask="url(#${id})"/></svg>`};
const drawTick=(svg,t,a,d=.42)=>{const k=bez((t-a)/d);svg.querySelector('mask path').style.strokeDashoffset=1-k;svg.style.visibility=t<a?'hidden':'visible'};

/* ---- the window of the program ---- */
const cv=$('#win'),cx=cv.getContext('2d',{alpha:true});
const cache=new Map();
async function img(n){if(cache.has(n)){const b=cache.get(n);cache.delete(n);cache.set(n,b);return b}
  const b=await createImageBitmap(await (await fetch('shots/'+n)).blob());cache.set(n,b);if(cache.size>7){const k=cache.keys().next().value;cache.get(k).close();cache.delete(k)}return b}
const key=(ks,t)=>{let i=0;while(i<ks.length-1&&t>=ks[i+1].t)i++;const a=ks[i],b=ks[i+1];if(!b)return{...a};const d=b.d||.9,k=io((t-(b.t-d))/d);const o={};for(const p in a)if(p!=='t'&&p!=='d')o[p]=t>b.t-d?lerp(a[p],b[p]??a[p],k):a[p];return o};
async function paint(shot,cam,rect){
  // a cut of the camera inside a fade: the picture that goes keeps its own camera (shot.cam)
  // shot: [{img,t}], the newest one before t, with a short fade over the previous one
  const {x,y,w}=cam,W=Math.round(rect.w),H=Math.round(rect.h),h=w*H/W,r=2;
  if(cv.width!==W||cv.height!==H){cv.width=W;cv.height=H}
  cv.style.left=rect.x+'px';cv.style.top=rect.y+'px';cv.style.width=W+'px';cv.style.height=H+'px';
  cx.imageSmoothingEnabled=true;cx.imageSmoothingQuality='high';
  cx.save();cx.clearRect(0,0,W,H);cx.beginPath();cx.roundRect(0,0,W,H,18);cx.clip();
  if(shot.prev&&shot.k<1){const q=shot.cam||cam;cx.drawImage(await img(shot.prev),q.x*r,q.y*r,q.w*r,q.w*H/W*r,0,0,W,H);cx.globalAlpha=shot.k}
  cx.drawImage(await img(shot.img),x*r,y*r,w*r,h*r,0,0,W,H);cx.restore();
  cx.strokeStyle='#CBD6BC';cx.lineWidth=2;cx.beginPath();cx.roundRect(1,1,W-2,H-2,17);cx.stroke()}
function pick(list,t){let i=0;while(i<list.length-1&&t>=list[i+1].t)i++;const s=list[i],p=list[i-1];const f=s.f??.12;return{img:s.img,prev:f>0&&p&&p.img!==s.img?p.img:null,k:f>0?clamp((t-s.t)/f):1,i,t:s.t}}
function cursorAt(list,t){// the pointer reaches a place just before the step taken there
  let i=0;while(i<list.length-1&&t>=list[i+1].t)i++;const a=list[i],b=list[i+1];if(!a.cur)return null;if(!b||!b.cur)return a.cur;const d=Math.min(b.mv||.55,b.t-a.t),lead=b.act==='click'?.12:0,k=io((t-(b.t-lead-d))/d);return[lerp(a.cur[0],b.cur[0],k),lerp(a.cur[1],b.cur[1],k)]}
window.lib={$,clamp,bez,io,lerp,D,SC,at,show,fade,rise,tickSvg,drawTick,key,paint,pick,cursorAt,cv};
