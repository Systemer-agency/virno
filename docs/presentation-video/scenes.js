'use strict';
// What is on the screen at a moment of the film: window.seek(seconds) draws it.
const {$,clamp,bez,io,lerp,D,SC,at,show,fade,rise,tickSvg,drawTick,key,paint,pick,cursorAt,cv}=window.lib;
const el=(p,html,css='')=>{const d=document.createElement('div');d.className='abs';d.style.cssText=css;d.innerHTML=html;p.appendChild(d);return d};
const G='#00A046',GI='#46DB7F';
const LOGO=['M222.18 296.95C219.62 296.95 217.61 294.94 217.61 292.38L217.61 136.98C217.61 134.42 219.62 132.41 222.18 132.41L261.79 132.41C264.35 132.41 266.36 134.42 266.36 136.98L266.36 292.38C266.36 294.94 264.35 296.95 261.79 296.95L222.18 296.95ZM308.1 296.95C305.55 296.95 303.53 294.94 303.53 292.38L303.53 136.98C303.53 134.42 305.55 132.41 308.1 132.41L347.72 132.41C350.28 132.41 352.29 134.42 352.29 136.98L352.29 158.31C360.82 140.94 375.44 130.58 394.95 130.58L399.52 130.58C402.08 130.58 404.09 132.6 404.09 135.16L404.09 170.87C404.09 173.43 402.08 175.44 399.52 175.44L390.37 175.44C365.08 175.44 352.29 181.77 352.29 214.68L352.29 292.38C352.29 294.94 350.28 296.95 347.72 296.95L308.1 296.95ZM435.41 296.95C432.85 296.95 430.84 294.94 430.84 292.38L430.84 136.98C430.84 134.42 432.85 132.41 435.41 132.41L475.02 132.41C477.58 132.41 479.59 134.42 479.59 136.98L479.59 155.27C489.95 139.12 502.75 129.37 521.03 129.37C561.56 129.37 584.71 152.98 584.71 194.94L584.71 292.38C584.71 294.94 582.7 296.95 580.14 296.95L540.53 296.95C537.97 296.95 535.96 294.94 535.96 292.38L535.96 204.81C535.96 181.77 525.6 171.78 509.48 171.78C490.56 171.78 479.59 181.77 479.59 208.1L479.59 292.38C479.59 294.94 477.58 296.95 475.02 296.95L435.41 296.95ZM782.04 214.68C782.04 263.74 746.45 300 698.25 300C650.07 300 614.45 263.74 614.45 214.68C614.45 165.63 650.07 129.37 698.25 129.37C746.45 129.37 782.04 165.63 782.04 214.68ZM733.29 214.68C733.29 190 718.42 171.78 698.25 171.78C678.11 171.78 663.21 190 663.21 214.68C663.21 239.36 678.11 257.59 698.25 257.59C718.42 257.59 733.29 239.36 733.29 214.68Z','M0.84 165.87C-0.62 163.77 -0.13 160.96 1.97 159.5L36.92 135.03C38.99 133.57 41.79 134.06 43.29 136.16L92.04 205.82C131.22 137.99 170.38 70.13 209.56 2.3C210.84 0.08 213.59 -0.65 215.78 0.63L252.74 21.96C254.96 23.24 255.7 25.98 254.42 28.2C202.65 117.85 150.91 207.49 99.14 297.11C97.52 299.94 94.78 300.06 92.92 297.38L0.84 165.87Z'];
// The word mark from docs/brand: the letters stand, the tick is written over them.
const logo=(w,tick)=>{const id='l'+tick.slice(1);return `<svg class="tick" width="${w}" viewBox="0 0 782.1 300" style="overflow:visible;display:block"><mask id="${id}" maskUnits="userSpaceOnUse" x="-40" y="-40" width="340" height="400"><path d="M-9 128 L95 275 L262 -19" stroke="#fff" stroke-width="94" fill="none" pathLength="1" stroke-dasharray="1 2" stroke-dashoffset="1"/></mask><path class="let" d="${LOGO[0]}" style="fill:#17201A"/><path d="${LOGO[1]}" style="fill:${tick}" mask="url(#${id})"/></svg>`};
const drawLogo=(box,t,a,b)=>{const s=box.querySelector('svg');show(s.querySelector('.let'),clamp((t-a)/.3),null);const k=bez((t-b)/.42);s.querySelector('mask path').style.strokeDashoffset=1-k;s.lastElementChild.style.visibility=t<b?'hidden':'visible'};

/* 1. The question of the end of a month */
const hook=$('#hook');
const hH=el(hook,'<h1 style="font-size:132px;line-height:140px;color:#fff">Кінець місяця</h1>','left:88px;top:104px');
const hQ=el(hook,'<h1 style="font-size:132px;line-height:140px;color:#fff">Чи все сходиться?</h1>','left:88px;top:104px');
const ROWS=[['Продажі','Продажі'],['Виписка банку','виписка'],['Зарплата','зарплата'],['Податкові накладні','податкові накладні']];
const table=(p,top,ink)=>{const L=ink?'var(--lineink)':'var(--line)',M=ink?'var(--mutedink)':'var(--muted)',C=ink?'#fff':'var(--ink)';
  const head=el(p,`<div style="display:flex;justify-content:space-between;font-size:26px;line-height:34px;font-weight:600;color:${M};padding:0 24px 18px 0"><span>Листопад 2026</span><span style="width:160px;text-align:center">Звірено</span></div>`,`left:88px;top:${top}px;width:1744px;border-bottom:2px solid ${L}`);
  const rows=ROWS.map((r,i)=>el(p,`<div style="display:flex;justify-content:space-between;align-items:center;height:112px;padding-right:24px"><span style="font-size:50px;font-weight:600;color:${C}">${r[0]}</span><span class="st" style="width:160px;text-align:center;font-size:50px;color:${M}">—</span></div>`,`left:88px;top:${top+54+i*114}px;width:1744px;border-bottom:2px solid ${L}`));
  return{head,rows}};
const hT=table(hook,388,true);

/* 2. The name */
const brand=$('#brand');
const bL=el(brand,logo(860,G),'left:530px;top:250px');
const bP=el(brand,'<div style="font-size:54px;line-height:70px;font-weight:600;text-align:center">Бухгалтерія, у якій видно,<br>що вже звірено</div>','left:360px;top:690px;width:1200px');

/* 3–9. The program */
// A scene has one caption, or two that follow each other: `alt` replaces the first at its time.
const caps=$('#caps'),CAP=[];
for(const [id,c0] of Object.entries(D.captions))for(const c of c0.alt?[{...c0,to:c0.alt.at},{...c0.alt,from:c0.alt.at}]:[c0]){
  const d=el(caps,`<div class="k">${c.k}</div><h2>${c.h}</h2>${c.p?`<p>${c.p}</p>`:''}${c.keys?`<div class="keys">${c.keys.map(k=>`<span class="key">${k}</span>`).join('')}</div>`:''}`);
  d.classList.add('cap');d.style.left='88px';d.style.top='176px';CAP.push({id,c,d,a:c.from??SC[id].start+(id===D.first?0:.12),b:c.to??SC[id].end})}
const reg=$('#reg');reg.innerHTML=D.steps.map(s=>`<div><b></b><i>—</i>${tickSvg(G)}<span>${s.label}</span></div>`).join('');
const regD=[...reg.children];

/* who */
const who=$('#who');const whoK=el(who,'<div style="font-size:26px;line-height:34px;font-weight:600;color:var(--muted)">Програма знає ваші правила</div>','left:88px;top:176px');
const WHO=D.who.map((w,i)=>el(who,`<div style="display:flex;align-items:center;height:128px;font-size:44px;line-height:50px;width:500px"><span>${w.h}</span></div>`,`left:88px;top:${236+i*130}px;width:500px;border-bottom:2px solid var(--line)`));

/* where the data live and what a package costs */
const own=$('#owner');
const oH=el(own,'<h1 style="font-size:92px;line-height:100px">База лишається вашою</h1>','left:88px;top:120px;width:1744px');
const oH2=el(own,'<h1 style="font-size:92px;line-height:100px">Перші 30 днів безкоштовно</h1>','left:88px;top:120px;width:1744px');
const tile=(x,ink,h,p,price)=>{const M=ink?'var(--mutedink)':'var(--muted)';const d=el(own,`<div style="padding:56px 60px"><div style="font-size:56px;line-height:64px;font-weight:700">${h}</div><div style="font-size:32px;line-height:46px;margin-top:22px;color:${M}">${p}</div></div><div class="pr" style="position:absolute;left:60px;bottom:52px"><span style="font-size:36px;color:${M}">від </span><span style="font-size:128px;line-height:128px;font-weight:700;letter-spacing:-.02em">${price}</span><span style="font-size:36px;color:${M}"> грн на місяць</span></div>`,`left:${x}px;top:310px;width:860px;height:560px`);d.classList.add('tile');if(ink)d.classList.add('ink');return d};
const oA=tile(88,true,'На вашому сервері','База й копії у вас.<br>Хостинг оплачуєте окремо.','390'),oB=tile(972,false,'На нашому сервері','Хостинг і щоденні копії вже в ціні.<br>Базу забираєте, коли схочете.','490');
const oN=el(own,'<div style="font-size:26px;line-height:36px;color:var(--muted)">У пакеті — нові версії й підтримка. Сама програма вільна, код відкрито: AGPL-3.0.</div>','left:88px;top:920px;width:1744px');

/* the last page */
const cta=$('#cta');
const cT=table(cta,388,false);cT.rows.forEach(r=>{const s=r.querySelector('.st');s.innerHTML=tickSvg(G,'height:62px;overflow:visible')});
const cQ=el(cta,'<h1 style="font-size:132px;line-height:140px">Спробуйте демо</h1>','left:88px;top:104px');
const cS=el(cta,'<div style="font-size:40px;line-height:54px">Без пароля й реєстрації, на готових даних</div>','left:88px;top:270px;width:1744px');
const cL=el(cta,logo(560,'#FFFFFF'),'left:88px;top:96px');
const cC=el(cta,'<h1 style="font-size:190px;line-height:196px;letter-spacing:-.03em">Цифри<br>сходяться</h1>','left:88px;top:372px;width:1744px');
const cU=el(cta,'<div style="display:flex;align-items:baseline;gap:40px"><span style="font-size:64px;line-height:76px;font-weight:700">virno.com.ua</span><span style="font-size:34px;line-height:44px">демо без пароля й реєстрації</span></div>','left:88px;top:842px;width:1744px');
const cN=el(cta,'<div style="font-size:24px;line-height:34px">Програма в активній розробці. Перед поданням звітності звіряйте суми. Підприємства, люди й суми у відео вигадані.</div>','left:88px;top:972px;width:1744px');

const bg=$('#bg'),flood=$('#flood'),cur=$('#cur'),work=$('#work');
const WIN={x:640,y:88,w:1216,h:760};
const has=id=>!!SC[id];
window.seek=async t=>{
  // backgrounds
  const inkOut=SC.hook.end;bg.style.background=t<inkOut?'var(--ink)':'var(--paper)';
  const fl=at('cta','Вірно')-.1,fk=bez((t-fl)/.7);flood.style.transform=`scaleX(${fk})`;flood.style.visibility=fk>0?'visible':'hidden';
  // hook
  show(hook,fade(t,-1,inkOut,.01,.25));
  if(t<inkOut){const q=at('hook','І одне');rise(hH,t,.15);if(t>q)show(hH,clamp(1-(t-q)/.25));rise(hQ,t,q+.27);show(hT.head,clamp((t-.5)/.4));
    ROWS.forEach((r,i)=>rise(hT.rows[i],t,at('hook',r[1])-.15,.5,10))}
  // brand
  const B=SC.brand;show(brand,fade(t,B.start,B.end,.25,.25));
  drawLogo(bL,t,B.start+.05,B.vo[0]-.05);rise(bP,t,at('brand','Українська'));
  // the program
  const S=D.scenes.find(s=>t>=s.start&&t<s.end)||D.scenes[D.scenes.length-1];
  const first=SC[D.first],lastEnd=D.tiles.t;const vis=fade(t,first.start,lastEnd,.35,.25);
  show(work,t>=first.start&&t<lastEnd?vis:0);
  if(t>=first.start&&t<lastEnd){
    for(const {id,c,d,a,b} of CAP){show(d,t>=a&&t<b?fade(t,a,b,.35,.15):0,null);
      if(c.press&&t>=a&&t<b){const tp=at(id,c.press),down=t>tp-.12&&t<tp+.16;d.querySelectorAll('.key').forEach(k=>{k.style.transform=down?'translateY(7px)':'';k.style.borderBottomWidth=down?'4px':'11px';k.style.marginBottom=down?'7px':'0'})}}
    const sh=D.shots[S.id],lt=t;const p=pick(sh,lt),cam=key(D.cams[S.id],lt);const cut=D.cams[S.id].find(c=>c.d<=.02&&c.t>p.t-.06&&c.t<=lt);if(cut)p.cam=key(D.cams[S.id],cut.t-.03);await paint(p,cam,WIN);
    show(cv,1,null);
    const c=D.cursor[S.id]===false?null:cursorAt(sh,lt);
    if(c){const k=WIN.w/cam.w,x=WIN.x+(c[0]-cam.x)*k,y=WIN.y+(c[1]-cam.y)*k;const inside=x>WIN.x&&x<WIN.x+WIN.w-14&&y>WIN.y&&y<WIN.y+WIN.h-20;const press=sh.some(e=>e.act==='click'&&t>e.t-.14&&t<e.t+.06);show(cur,inside&&t>S.start+.2?1:0,null);cur.style.transform=`translate(${x-4}px,${y-4}px) scale(${press?.86:1})`;cur.style.transformOrigin='4px 4px'}else show(cur,0,null);
    const r0=SC[D.steps[0].id].start,r1=SC[D.steps[D.steps.length-1].end||D.steps[D.steps.length-1].id].end;
    show(reg,fade(t,r0,r1,.4,.2),null);
    D.steps.forEach((s,i)=>{const d=regD[i],a=SC[s.id].start,b=SC[s.endScene||s.id].end,dn=s.redo&&t>=s.undo?s.redo:s.done;const on=t>=a&&t<b;d.querySelector('span').style.cssText=on||t>=dn?'color:var(--ink);font-weight:'+(on?600:400):'';show(d.querySelector('i'),t<dn?1:0,null);drawTick(d.querySelector('.tick'),t,dn);d.querySelector('b').style.transform=`scaleX(${clamp((t-a)/(b-a))})`});
  }
  // who: the names over the same window
  const W=SC.who;show(who,W&&t>=W.start&&t<W.end?fade(t,W.start+.1,W.end,.35,.2):0,null);
  if(W&&t>=W.start&&t<W.end){let on=0;D.who.forEach((w,i)=>{if(t>=at('who',w.say)-.1)on=i});WHO.forEach((d,i)=>{const s=d.querySelector('span');const y=i===on||t>=at('who',D.whoAll)-.1;s.style.fontWeight=y?700:400;s.style.color=y?'var(--ink)':'var(--muted)'})}
  // the owner's tiles and the prices
  const O=D.tiles,P=SC.price;show(own,t>=O.t&&t<P.end?fade(t,O.t,P.end,.3,.25):0,null);
  const sw=P.vo[0]+(P.vo[1]-P.vo[0])*.55;const ps=at('price','Перші')-.1;
  show(oH,t<ps?clamp((t-O.t)/.3):clamp(1-(t-ps)/.2),null);if(t>=ps)rise(oH2,t,ps+.15);else show(oH2,0);
  rise(oA,t,at('owner','на вашому')-.15);rise(oB,t,at('owner','на нашому')-.25);
  const pa=at('price','від')-.1;[oA,oB].forEach((x,i)=>rise(x.querySelector('.pr'),t,pa+i*.35));rise(oN,t,P.start+.6);
  // the last page
  const C=SC.cta;show(cta,t>=C.start?clamp((t-C.start)/.3):0,null);
  if(t>=C.start){const o=clamp(1-(t-fl)/.25);[cQ,cS].forEach((x,i)=>{t<fl?rise(x,t,C.start+.1+i*.15):show(x,o)});show(cT.head,Math.min(o,clamp((t-C.start-.3)/.3)));
    cT.rows.forEach((r,i)=>{show(r,Math.min(o,clamp((t-C.start-.3-i*.05)/.3)));drawTick(r.querySelector('.tick'),t,C.start+.9+i*.42)});
    drawLogo(cL,t,fl+.35,fl+.55);rise(cC,t,at('cta','Цифри')-.1);rise(cU,t,at('cta','сходяться')+.45);rise(cN,t,at('cta','сходяться')+.9)}
};
window.ready=document.fonts.load('700 40px P','Аa').then(()=>Promise.all(['400 20px P','600 20px P'].map(f=>document.fonts.load(f,'Аa'))));
