/* virno, сайт. Без сторонніх бібліотек. */
(function () {
  'use strict';
  /* Програма раніше відкривалася на першій сторінці. Старі закладки мають вигляд «/#/…», а програма,
     встановлена з браузера, стартує з «/»: ведемо їх у програму. Перша сторінка демо теж стоїть на «/», але там програма сама
     веде на неї. */
  if (location.pathname === '/' && !document.querySelector('main#demo') && (/^#\/./.test(location.hash) || matchMedia('(display-mode: standalone)').matches || navigator.standalone)) { location.replace('/login' + location.hash); return; }
/* ---- поле цифр: справжні цифри сходяться у форму ---- */
var FIELD_V = [
'#version 300 es',
'precision highp float;',
'layout(location=0) in vec4 a;',   // chaos xy, target xy
'layout(location=1) in vec4 b;',   // window xy, window size, keep
'layout(location=2) in vec4 s;',   // order, rand, size, glyph
'uniform vec2 R; uniform float D,T,P,Z; uniform vec3 M; uniform vec4 F;',
'out float vG; out float vA; out vec3 vC; out float vR;',
'uniform vec3 cInk,cTick,cOn,cWin;',
'float e(float x){x=clamp(x,0.,1.);return x*x*x*(x*(x*6.-15.)+10.);}',
'float o(float x){x=clamp(x,0.,1.);return 1.-pow(1.-x,4.);}',
'void main(){',
'  float r=s.y, r2=fract(r*57.31), r3=fract(r*131.7);',
'  float k=o((T-.15-s.x*1.05-r*.35)/1.25);',
'  vec2 c=a.xy+vec2(sin(Z*.5+r*40.),cos(Z*.4+r2*37.))*14.+vec2(0.,Z*6.*(r2-.3));',
'  vec2 d=a.zw-c; vec2 p=mix(c,a.zw,k)+vec2(-d.y,d.x)*.32*sin(k*3.1416)*(r2-.5);',
'  p+=k*vec2(sin(Z*1.1+r*60.),cos(Z*.9+r3*50.))*.9;',
'  vec2 q=p-M.xy; float l=length(q); p+=q/max(l,1.)*M.z*exp(-l*l/9800.)*74.;',
'  float w=e(P*1.6-r*.6);',
'  vec2 g=b.xy-p; p+=g*w+vec2(-g.y,g.x)*.22*sin(w*3.1416)*(r3-.35);',
'  float z=mix(s.z*(.72+.28*k),b.z,w);',
'  gl_Position=vec4(p.x/R.x*2.-1.,1.-p.y/R.y*2.,0.,1.);',
'  gl_PointSize=z*D;',
'  float in_=step(distance(p,F.xy),F.z);',
'  vec3 dry=mix(cInk,cTick,smoothstep(.35,.95,k));',
'  vC=mix(mix(dry,cOn,in_),cWin,e(w*1.7-.55));',
'  vA=mix(.34+.66*k,b.w,e(w*1.4-.4))*F.w*smoothstep(0.,.25,T+r*.1);',
'  vG=floor(mod(s.w+(r3>.9?floor(Z*(1.+r2*3.)):0.),10.));',
'  vR=(1.-k)*(r-.5)*2.4;',
'}'].join('\n');
var FIELD_F = [
'#version 300 es',
'precision highp float;',
'in float vG; in float vA; in vec3 vC; in float vR; out vec4 c; uniform sampler2D A;',
'void main(){',
'  vec2 u=gl_PointCoord-.5; float x=cos(vR),y=sin(vR); u=mat2(x,y,-y,x)*u+.5;',
'  if(u.x<0.||u.y<0.||u.x>1.||u.y>1.)discard;',
'  float m=texture(A,vec2((vG+u.x)/10.,u.y)).a*vA; if(m<.01)discard; c=vec4(vC*m,m);',
'}'].join('\n');
function rgb(h) { return [1, 3, 5].map(function (i) { return parseInt(h.substr(i, 2), 16) / 255; }); }
function Field(cv, o) {
  this.cv = cv; this.o = o; this.t = 0; this.p = 0; this.fade = 1; this.flood = [0, 0, 0]; this.m = [0, 0, 0]; this.mt = [0, 0, 0]; this.z = 0; this.on = false;
  var g = this.g = cv.getContext('webgl2', { alpha: true, antialias: false, premultipliedAlpha: true, powerPreference: 'low-power' });
  if (!g) return;
  var pr = this.pr = g.createProgram(), sh = function (t, src) { var x = g.createShader(t); g.shaderSource(x, src); g.compileShader(x); if (!g.getShaderParameter(x, g.COMPILE_STATUS)) throw new Error(g.getShaderInfoLog(x)); g.attachShader(pr, x); };
  sh(g.VERTEX_SHADER, FIELD_V); sh(g.FRAGMENT_SHADER, FIELD_F); g.linkProgram(pr); g.useProgram(pr);
  this.u = {}; ['R', 'D', 'T', 'P', 'Z', 'M', 'F', 'cInk', 'cTick', 'cOn', 'cWin'].forEach(function (n) { this.u[n] = g.getUniformLocation(pr, n); }, this);
  var S = 72, at = document.createElement('canvas'); at.width = S * 10; at.height = S; var x = at.getContext('2d');
  x.font = '600 ' + S * .98 + 'px "IBM Plex Sans",sans-serif'; x.textAlign = 'center'; x.textBaseline = 'alphabetic';
  for (var i = 0; i < 10; i++) x.fillText(i, S * (i + .5), S * .85);
  g.bindTexture(g.TEXTURE_2D, g.createTexture()); g.texImage2D(g.TEXTURE_2D, 0, g.RGBA, g.RGBA, g.UNSIGNED_BYTE, at); g.generateMipmap(g.TEXTURE_2D);
  g.texParameteri(g.TEXTURE_2D, g.TEXTURE_MIN_FILTER, g.LINEAR_MIPMAP_LINEAR); g.texParameteri(g.TEXTURE_2D, g.TEXTURE_WRAP_S, g.CLAMP_TO_EDGE);
  g.enable(g.BLEND); g.blendFunc(g.ONE, g.ONE_MINUS_SRC_ALPHA);
  this.buf = [0, 1, 2].map(function (i) { var b = g.createBuffer(); g.bindBuffer(g.ARRAY_BUFFER, b); g.enableVertexAttribArray(i); g.vertexAttribPointer(i, 4, g.FLOAT, false, 0, 0); return b; });
  var c = o.colors || {}; g.uniform3fv(this.u.cInk, rgb(c.ink || '#17201A')); g.uniform3fv(this.u.cTick, rgb(c.tick || '#00A046')); g.uniform3fv(this.u.cOn, rgb(c.on || '#FFFFFF')); g.uniform3fv(this.u.cWin, rgb(c.win || '#17201A'));
  this.ok = true; this.size();
}
/* розкласти цифри: де починають, де сходяться, куди лягають у вікні програми */
Field.prototype.size = function () {
  if (!this.ok) return;
  var g = this.g, W = this.w = this.cv.clientWidth, H = this.h = this.cv.clientHeight; if (!W || !H) return;
  var D = this.d = Math.min(devicePixelRatio || 1, 2); this.cv.width = W * D; this.cv.height = H * D; g.viewport(0, 0, W * D, H * D);
  var box = this.o.box(W, H), max = this.o.max || (W < 700 ? 2300 : 4600), q = .5, cw = Math.ceil(box.w * q), ch = Math.ceil(box.h * q);
  var c = document.createElement('canvas'); c.width = cw; c.height = ch; var x = c.getContext('2d', { willReadFrequently: true }); this.o.draw(x, cw, ch);
  var px = x.getImageData(0, 0, cw, ch).data, n = 0, i; for (i = 3; i < px.length; i += 4) if (px[i] > 127) n++;
  var area = n / q / q, step = Math.max(this.o.step || (W < 700 ? 6.2 : 8), Math.sqrt(area / max)), pts = [], sd = 7, rnd = function () { sd = (sd * 16807) % 2147483647; return sd / 2147483647; };
  for (var yy = 0; yy < box.h; yy += step) for (var xx = 0; xx < box.w; xx += step) {
    var a = xx + rnd() * step, b = yy + rnd() * step, ix = (Math.min(ch - 1, b * q | 0) * cw + Math.min(cw - 1, a * q | 0)) * 4 + 3;
    if (px[ix] > 127) pts.push([a, b]);
  }
  for (i = pts.length - 1; i > 0; i--) { var j = rnd() * (i + 1) | 0, t = pts[i]; pts[i] = pts[j]; pts[j] = t; }
  var N = this.n = pts.length, A = new Float32Array(N * 4), B = new Float32Array(N * 4), S = new Float32Array(N * 4), slots = this.o.slots ? this.o.slots(W, H) : [];
  for (i = 0; i < N; i++) {
    var k = pts[i], w = slots.length ? slots[i % slots.length] : [W / 2, H / 2, 0], keep = i < slots.length;
    A.set([rnd() * W * 1.1 - W * .05, rnd() * H * 1.1 - H * .1, box.x + k[0], box.y + k[1]], i * 4);
    B.set([w[0], w[1], keep ? w[2] : w[2] * .6, keep ? 1 : 0], i * 4);
    S.set([this.o.order(k[0] / box.w, k[1] / box.h), rnd(), step * (1.35 + rnd() * rnd() * 1.5), rnd() * 10], i * 4);
  }
  [A, B, S].forEach(function (v, m) { g.bindBuffer(g.ARRAY_BUFFER, this.buf[m]); g.bufferData(g.ARRAY_BUFFER, v, g.STATIC_DRAW); }, this);
};
Field.prototype.draw = function () {
  if (!this.ok || !this.n) return; var g = this.g, u = this.u;
  g.clearColor(0, 0, 0, 0); g.clear(g.COLOR_BUFFER_BIT); if (this.fade <= 0) return;
  for (var i = 0; i < 3; i++) this.m[i] += (this.mt[i] - this.m[i]) * (i < 2 ? .22 : .08);
  g.uniform2f(u.R, this.w, this.h); g.uniform1f(u.D, this.d); g.uniform1f(u.T, this.t); g.uniform1f(u.P, this.p); g.uniform1f(u.Z, this.z); g.uniform3fv(u.M, this.m); g.uniform4f(u.F, this.flood[0], this.flood[1], this.flood[2], this.fade);
  g.drawArrays(g.POINTS, 0, this.n);
};
Field.prototype.point = function (host) {
  var f = this; if (!matchMedia('(hover:hover)').matches) return;
  host.addEventListener('pointermove', function (e) { var r = f.cv.getBoundingClientRect(); f.mt[0] = e.clientX - r.left; f.mt[1] = e.clientY - r.top; f.mt[2] = 1; if (f.m[2] < .02) { f.m[0] = f.mt[0]; f.m[1] = f.mt[1]; } });
  host.addEventListener('pointerleave', function () { f.mt[2] = 0; });
};

  var $ = function (s, r) { return (r || document).querySelector(s); };
  var $$ = function (s, r) { return Array.prototype.slice.call((r || document).querySelectorAll(s)); };
  var still = matchMedia('(prefers-reduced-motion: reduce)');
  var NB = '\u00a0';
  var money = function (kop) {
    var s = Math.round(Math.abs(kop)).toString().padStart(3, '0');
    return (kop < 0 ? '\u2212' : '') + s.slice(0, -2).replace(/\B(?=(\d{3})+$)/g, NB) + ',' + s.slice(-2);
  };
  var el = function (tag, cls, text) { var e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
  var tick = function (fresh) { var t = el('span', 'v-tick' + (fresh ? ' v-tick--new' : '')); t.setAttribute('role', 'img'); t.setAttribute('aria-label', 'Уже в обліку'); return t; };

  /* логотип у шапці: v виростає в галочку */
  function play() {
    if (still.matches) return;
    $$('.v-header .lg').forEach(function (l) { l.classList.remove('play'); void l.getBoundingClientRect(); l.classList.add('play'); });
  }
  play();

  /* меню на телефоні */
  $$('.v-menu').forEach(function (m) {
    m.addEventListener('click', function (e) { if (e.target.closest('a')) m.open = false; });
    m.addEventListener('keydown', function (e) { if (e.key === 'Escape' && m.open) { m.open = false; $('summary', m).focus(); } });
  });

  /* від числа до документа */
  var trace = $('#shliakh');
  if (trace) {
    var views = $$('[data-level]', trace), crumbs = $$('[data-go]', trace), docs = $$('[data-doc]', trace), doc = null;
    var go = function (n, focus) {
      views.forEach(function (v) { var k = v.dataset.level - n; v.dataset.pos = Math.max(k, -1); v.inert = k !== 0; });
      crumbs.forEach(function (c) {
        var k = +c.dataset.go;
        if (k === n) c.setAttribute('aria-current', 'step'); else c.removeAttribute('aria-current');
        c.disabled = k > n && !(k === 3 && doc && n === 2);
      });
      if (n === 3) docs.forEach(function (d) { d.hidden = d.dataset.doc !== doc; });
      if (focus) { var h = $('[data-level="' + n + '"] ' + (n === 3 ? '[data-doc="' + doc + '"] ' : '') + 'h3', trace); h.tabIndex = -1; h.focus({ preventScroll: true }); }
    };
    trace.addEventListener('click', function (e) {
      var b = e.target.closest('[data-go],[data-to],[data-open]'); if (!b || b.disabled) return;
      if (b.dataset.open) { doc = b.dataset.open; go(3, true); }
      else if (b.dataset.to) go(+b.dataset.to, true);
      else go(+b.dataset.go);
    });
    go(1);
  }

  /* документ без миші */
  var kd = $('#dokument');
  if (kd) {
    var goods = [['Цукор білий', 1600, 6000], ['Кава в зернах смажена', 500, 48000], ['Чай чорний листовий', 240, 30000], ['Доставка', 1, 360000]];
    var rows, next, posted, fresh, pad = $('#klavishi'), body = $('tbody', kd), total = $('[data-total]', kd), vat = $('[data-vat]', kd), state = $('[data-state]', kd), say = $('[data-say]', kd);
    var qty = function (n) { return n.toString().replace(/\B(?=(\d{3})+$)/g, NB); };
    var draw = function () {
      body.textContent = '';
      rows.forEach(function (r, i) {
        var tr = el('tr', i === fresh ? 'new' : ''), th = el('th', '', r[0]); th.scope = 'row';
        tr.append(th, el('td', '', qty(r[1])), el('td', 'opt', money(r[2])), el('td', '', money(r[1] * r[2]))); body.append(tr);
      });
      var sum = rows.reduce(function (a, r) { return a + r[1] * r[2]; }, 0);
      total.textContent = money(sum); vat.textContent = money(sum / 6);
      state.textContent = posted ? 'Проведено' : 'Чернетка'; state.className = 'v-status' + (posted ? ' v-status--ok' : '');
      $$('button', pad).forEach(function (b) {
        var k = b.dataset.key;
        b.disabled = posted ? k !== 'new' : (k === 'new' || (k === 'ins' || k === 'f9') && rows.length > 5 || (k === 'del' || k === 'f9' || k === 'post') && !rows.length);
        if (k === 'new') b.hidden = !posted;
      });
    };
    var act = function (k, quiet) {
      if (posted && k !== 'new') return;
      if (k === 'ins' && rows.length < 6) { rows.push(goods[next++ % 4]); fresh = rows.length - 1; say.textContent = 'Додано рядок: ' + rows[fresh][0]; }
      else if (k === 'f9' && rows.length && rows.length < 6) { rows.push(rows[rows.length - 1]); fresh = rows.length - 1; say.textContent = 'Скопійовано рядок: ' + rows[fresh][0]; }
      else if (k === 'del' && rows.length) { say.textContent = 'Вилучено рядок: ' + rows.pop()[0]; fresh = -1; }
      else if (k === 'post' && rows.length) { posted = true; fresh = -1; say.textContent = 'Документ проведено'; }
      else if (k === 'new') { start(); say.textContent = 'Новий документ'; }
      draw();
      if (quiet) return;
      if (k === 'post') $('[data-key=new]', pad).focus({ preventScroll: true });
      if (k === 'new') $('[data-key=ins]', pad).focus({ preventScroll: true });
    };
    var start = function () { rows = [goods[0]]; next = 1; posted = false; fresh = -1; };
    pad.addEventListener('click', function (e) { var b = e.target.closest('[data-key]'); if (b && !b.disabled) act(b.dataset.key); });
    kd.parentNode.addEventListener('keydown', function (e) {
      var k = e.key === 'Insert' ? 'ins' : e.key === 'F9' ? 'f9' : e.key === 'Delete' ? 'del' : e.key === 'Enter' && e.ctrlKey ? 'post' : null;
      if (k === 'ins' && posted) k = 'new';
      if (!k) return;
      e.preventDefault();
      var b = $('[data-key=' + k + ']', pad); if (b.disabled) return;
      b.classList.add('hit'); setTimeout(function () { b.classList.remove('hit'); }, 140); act(k);
    });
    start(); draw(); var host = kd.closest('.kb-s'); if (host) host.act = act;
  }

  /* хто ви */
  $$('[data-who-for]').forEach(function (f) {
    var lists = $$('[data-who-list]');
    f.addEventListener('change', function (e) { lists.forEach(function (l) { l.hidden = l.dataset.whoList !== e.target.value; }); });
  });

  /* добір розділів */
  var tools = $('#dobir');
  if (tools) {
    var items = $$('.s-list>li[data-w]'), count = $('#skilky'), none = $('#nemaie'), q = $('#poshuk');
    var norm = function (s) { return s.toLowerCase().replace(/[\u2019'\u02bc]/g, ''); };
    var filter = function () {
      var w = $('input[name=who]:checked', tools).value, words = norm(q.value).split(/\s+/).filter(Boolean), n = 0;
      items.forEach(function (i) {
        var t = norm(i.textContent), ok = (w === 'all' || i.dataset.w.split(' ').indexOf(w) >= 0) && words.every(function (x) { return t.indexOf(x) >= 0; });
        i.hidden = !ok; if (ok) n++;
      });
      count.textContent = 'Показано ' + n + ' з ' + items.length; none.hidden = n > 0;
    };
    tools.addEventListener('input', filter); tools.addEventListener('submit', function (e) { e.preventDefault(); });
    $('#skynuty').addEventListener('click', function () { q.value = ''; $('input[value=all]', tools).checked = true; filter(); q.focus(); });
    filter();
  }

  /* копіювання команд */
  $$('[data-copy]').forEach(function (b) {
    var was = b.textContent;
    b.addEventListener('click', function () {
      var t = $('pre', b.parentNode).textContent, done = function (m) { b.textContent = m; setTimeout(function () { b.textContent = was; }, 2200); };
      if (!navigator.clipboard) return done('Виділіть текст і скопіюйте');
      navigator.clipboard.writeText(t).then(function () { done('Скопійовано'); }, function () { done('Виділіть текст і скопіюйте'); });
    });
  });

  /* ================= нова головна ================= */
  var clamp = function (x, a, b) { return Math.min(b, Math.max(a, x)); };
  var ramp = function (x, a, b) { x = clamp((x - a) / (b - a), 0, 1); return x * x * (3 - 2 * x); };
  var TICK = 'M0.86 -43.02C0.38 -43.71 0.54 -44.63 1.23 -45.11L12.7 -53.14C13.38 -53.62 14.3 -53.46 14.79 -52.77L30.79 -29.91C43.65 -52.17 56.5 -74.44 69.36 -96.7C69.78 -97.43 70.68 -97.67 71.4 -97.25L83.53 -90.25C84.26 -89.83 84.5 -88.93 84.08 -88.2C67.09 -58.78 50.11 -29.36 33.12 0.05C32.59 0.98 31.69 1.02 31.08 0.14L0.86 -43.02Z', TB = [0.58,-97.46,84.28,0.77], LINE = [[7.0, -49.1], [19.2, -31.6], [31.5, -14.1], [54.5, -53.9], [77.5, -93.8]];
  var tickBox = function (W, H) {
    if (W > 900 && W > H) { var h = Math.min(H * .98, W * .72), w = h * 0.852; return { x: W - w * .885, y: H * .015, w: w, h: h }; }
    var w2 = Math.min(W * .9, H * .43); return { x: W - w2 - W * .02, y: H * .075, w: w2, h: w2 / 0.852 };
  };
  var drawTick = function (x, w, h) { x.setTransform(w / (TB[2] - TB[0]), 0, 0, h / (TB[3] - TB[1]), 0, 0); x.translate(-TB[0], -TB[1]); x.fill(new Path2D(TICK)); };
  var tickOrder = (function () {
    var P = [], L = 0, i, j;  for (i = 0; i < 4; i++) { var a = LINE[i], b = LINE[i + 1], d = Math.hypot(b[0] - a[0], b[1] - a[1]); for (j = 0; j < 16; j++) P.push([a[0] + (b[0] - a[0]) * j / 16, a[1] + (b[1] - a[1]) * j / 16, L + d * j / 16]); L += d; }
    return function (fx, fy) { var x = TB[0] + fx * (TB[2] - TB[0]), y = TB[1] + fy * (TB[3] - TB[1]), m = 1e9, u = 0; P.forEach(function (p) { var d = Math.hypot(p[0] - x, p[1] - y); if (d < m) { m = d; u = p[2] / L; } }); return u; };
  })();
  var fontsReady = document.fonts ? Promise.all([document.fonts.load('600 72px "IBM Plex Sans"', '0123456789'), document.fonts.load('700 72px "IBM Plex Sans"', 'Ц20')]) : Promise.resolve();
  var frames = [], last = 0, running = false;
  var loop = function (now) { var dt = Math.min(.05, (now - last) / 1000 || .016), go = false; last = now; frames.forEach(function (f) { go = f(dt) || go; }); running = go; if (go) requestAnimationFrame(loop); };
  var kick = function () { if (!running) { running = true; last = performance.now(); requestAnimationFrame(loop); } };
  var seen = function (host, fn) { new IntersectionObserver(function (e) { fn(e[e.length - 1].isIntersecting); }).observe(host); };

  /* числа, що набігають */
  var roll = function (box) {
    $$('.n', box).forEach(function (e) {
      var v = Math.round(parseFloat(e.dataset.n.replace(/\s/g, '').replace(',', '.')) * 100), d = +e.dataset.d || 0, t0 = performance.now() + d; cancelAnimationFrame(e._r);
      if (still.matches) { e.textContent = money(v); return; }
      e.textContent = money(0);
      var f = function (now) { var k = clamp((now - t0) / 850, 0, 1); e.textContent = money(v * (1 - Math.pow(1 - k, 3))); if (k < 1) e._r = requestAnimationFrame(f); }; e._r = requestAnimationFrame(f);
    });
  };

  /* фільм: цифри сходяться в галочку, лягають у вікно, а далі місяць */
  var film = $('#film');
  if (film) (function () {
    var stage = $('.stage', film), hero = $('.hero', film), win = $('.win', film), appEl = $('.app', film), flood = $('.flood', film), cv = $('.gl', film);
    var arts = $$('.tale article', film), scenes = $$('.sc', film), menu = $$('aside p', film), days = $$('.days li', film), field = null, vis = false, T = 0, S0 = 1.12, cur = -2, H = 1, W = 1;
    var slots = function () {
      var st = win.style.transform; win.style.transform = 'none';
      var a = appEl.getBoundingClientRect(), s = stage.getBoundingClientRect(), e = parseFloat(getComputedStyle(appEl).fontSize); win.style.transform = st;
      var side = getComputedStyle($('aside', appEl)).display !== 'none', x0 = a.left - s.left + (side ? 6.7 : 1.4) * e, x1 = a.right - s.left - 1.4 * e, y0 = a.top - s.top + (side ? 9 : 6) * e, y1 = a.bottom - s.top - 2 * e, o = [], cw = .66 * e, cols = side ? [.26, .5, .68, .84, 1] : [.42, .72, 1];
      for (var y = y0; y < y1; y += 2.15 * e) cols.forEach(function (c, ci) { var n = ci ? 8 : 14, r = x0 + (x1 - x0) * c; for (var i = 0; i < n; i++) { var x = r - (i + (i > 1) * .4 + (i > 4) * .4) * cw; if (x > x0) o.push([x, y, 1.12 * e]); } });
      return o;
    };
    var setScene = function (i) {
      if (i === cur) return; film.style.setProperty('--dir', i > cur ? 1 : -1); cur = i;
      film.classList.toggle('in', i >= 0); film.dataset.scene = i; win.classList.toggle('blank', i < 0);
      arts.forEach(function (a, k) { a.classList.toggle('on', k === i); });
      var want = i < 0 ? 0 : [12, 12, 27, 30, 30, 30, 21][i]; $$('.num span', film).forEach(function (s) { var on = +s.dataset.num === want; if (s.classList.contains('on') !== on) { s.classList.toggle('was', !on && true); if (on) { s.classList.remove('was'); void s.offsetWidth; } s.classList.toggle('on', on); } });
      scenes.forEach(function (s, k) { s.classList.toggle('on', k === i); if (k === i) { menu.forEach(function (p) { p.classList.toggle('on', p.dataset.m === s.dataset.m); }); roll(s); } });
      days.forEach(function (d, k) { d.classList.toggle('done', k <= i); d.classList.toggle('now', k === i); if (k === i) $('button', d).setAttribute('aria-current', 'step'); else $('button', d).removeAttribute('aria-current'); });
    };
    var tip = [0, 0], RM = 0;
    var place = function () {
      W = stage.clientWidth; H = stage.clientHeight; if (!W) return; var b = tickBox(W, H); tip = [Math.min(W, b.x + b.w * .93), Math.max(0, b.y)]; RM = Math.hypot(Math.max(tip[0], W - tip[0]), Math.max(tip[1], H - tip[1])) + 40;
    };
    var pos = function () { return H ? -film.getBoundingClientRect().top / H : 0; };
    var paint = function () {
      var t = Math.max(0, pos()), w = ramp(t, .1, .92), k = ramp(T, 1.75, 2.75), r = k * RM; if (t > .05) r = RM;
      hero.style.opacity = 1 - ramp(t, .1, .5); hero.style.transform = 'translateY(' + (-t * H * .34).toFixed(1) + 'px)'; hero.style.visibility = t > .52 ? 'hidden' : '';
      win.style.opacity = ramp(t, .12, .42); win.style.transform = 'translateY(' + ((1 - w) * H * .62).toFixed(1) + 'px) scale(' + (.8 + .2 * w).toFixed(4) + ')';
      flood.style.clipPath = r >= RM ? 'none' : 'circle(' + r.toFixed(1) + 'px at ' + tip[0].toFixed(1) + 'px ' + tip[1].toFixed(1) + 'px)';
      document.body.classList.toggle('wet', r > RM * .55);
      setScene(t < S0 ? -1 : clamp(Math.floor(t - S0), 0, 6));
      if (cur >= 0) days[cur].firstChild.style.setProperty('--f', clamp(t - S0 - cur, 0, 1).toFixed(3));
      days.forEach(function (d, i) { if (i !== cur) d.firstChild.style.setProperty('--f', i < cur ? 1 : 0); });
      if (field && field.ok) { field.flood = [tip[0], tip[1], r]; field.p = still.matches ? 0 : ramp(t, .1, 1.05) * .35 + clamp((t - .1) / .95, 0, 1) * .65; field.fade = still.matches ? 1 - ramp(t, .1, .4) : 1 - ramp(t, 1.1, 1.34); field.t = T; }
      return t;
    };
    place(); win.classList.add('blank');
    if (still.matches || pos() > .15) T = 9; else film.classList.add('play');
    fontsReady.then(function () {
      try { field = new Field(cv, { box: tickBox, draw: drawTick, order: tickOrder, slots: slots }); } catch (e) { field = null; }
      if (!field || !field.ok) { film.classList.add('nogl'); }
      else field.point(stage);
      if (matchMedia('(hover:hover)').matches && !still.matches) stage.addEventListener('pointermove', function (e) { if (cur < 0) return; appEl.style.setProperty('--ry', ((e.clientX / W - .5) * 5).toFixed(2) + 'deg'); appEl.style.setProperty('--rx', ((.5 - e.clientY / H) * 4).toFixed(2) + 'deg'); });
      frames.push(function (dt) {
        if (!vis) return false; T += dt; var t = paint();
        if (field && field.ok) { if (!still.matches) field.z += dt; if (t < 1.4 || field._last) { field.draw(); field._last = t < 1.4; } }
        return t < 1.45 && !still.matches || T < 3;
      });
      seen(film, function (v) { vis = v; if (v) { place(); if (field && (field.w !== cv.clientWidth || field.h !== cv.clientHeight)) field.size(); kick(); } else if (!film.offsetHeight && !$$('.top').some(function (t) { return t.offsetHeight; })) document.body.classList.remove('wet'); });
    });
    addEventListener('scroll', function () { if (vis) { paint(); kick(); } }, { passive: true });
    var rw = 0; addEventListener('resize', function () { place(); if (field && film.offsetHeight && (innerWidth !== rw || innerWidth > 900)) { rw = innerWidth; field.size(); } paint(); kick(); });
    film.addEventListener('click', function (e) {
      var b = e.target.closest('[data-film]'); if (!b) return; e.preventDefault();
      scrollTo({ top: scrollY + film.getBoundingClientRect().top + (S0 + +b.dataset.film + .3) * H, behavior: still.matches ? 'auto' : 'smooth' });
    });
    paint();
  })();

  /* верх інших сторінок: цифри сходяться в знак сторінки */
  $$('.top[data-shape]').forEach(function (s) {
    var cv = $('.gl', s), field = null, vis = false, T = 0, txt = s.dataset.shape;
    var box = function (W, H) { var wide = W > 900, h = wide ? H * .8 : H * .42, w = wide ? W * .5 : W * .74; if (!wide) h = Math.min(h, $('h1', s).getBoundingClientRect().top - s.getBoundingClientRect().top - 82); return { x: W - w - (wide ? W * .02 : 8), y: wide ? H * .1 : 70, w: w, h: h }; };
    var draw = function (x, w, h) { if (txt === 'sys') { var q = Math.min(w, h) / 166.2; x.setTransform(q, 0, 0, q, w - 166.2 * q - w * .04, (h - 166.2 * q) / 2); x.fill(new Path2D('M166.2 97.61L118.14 97.61L152.12 131.59L131.6 152.12L97.61 118.13L97.61 166.2L68.58 166.2L68.58 118.14L34.6 152.12L14.08 131.59L48.06 97.61L0 97.61L0 68.58L48.06 68.58L14.08 34.6L34.6 14.07L68.58 48.05L68.58 0L97.61 0L97.61 48.06L131.6 14.07L152.12 34.6L118.13 68.58L166.2 68.58Z')); return; }
      if (txt === 'sum') { var k = Math.min(w / 100, h / 124); x.setTransform(k, 0, 0, k, w - 96 * k, (h - 120 * k) / 2); x.fill(new Path2D('M0 0H92V22H36L66 60L36 98H94V120H0V101L33 60L0 19Z')); return; } x.textAlign = 'right'; x.textBaseline = 'alphabetic'; var z = h * 1.28; x.font = '700 ' + z + 'px "IBM Plex Sans"'; var m = x.measureText(txt).width; if (m > w) { z *= w / m; x.font = '700 ' + z + 'px "IBM Plex Sans"'; } x.fillText(txt, w, h * .5 + z * .35); };
    seen(s, function (v) {
      vis = v; if (!v) return; document.body.classList.add('wet');
      fontsReady.then(function () {
        if (!field) { try { field = new Field(cv, { box: box, draw: draw, order: function (x) { return x; }, max: 3000 }); field.point(s); } catch (e) { field = { ok: false }; } if (still.matches) T = 9; }
        else if (field.ok && field.w !== cv.clientWidth) field.size(); kick();
      });
    });
    frames.push(function (dt) { if (!vis || !field || !field.ok) return false; T += dt; field.t = T; if (!still.matches) field.z += dt; field.flood = [0, 0, 1e5]; field.draw(); return !still.matches; });
    addEventListener('resize', function () { if (field && field.ok && s.offsetHeight && field.w !== cv.clientWidth) { field.size(); kick(); } });
  });

  /* шапка: ховається вниз, повертається вгору */
  var head = $('.v-header'), ly = 0;
  if (head) addEventListener('scroll', function () {
    var y = scrollY, m = $('.v-menu', head); if (m && m.open) return;
    if (y < 40) head.classList.remove('fix', 'up'); else if (y > 420) head.classList.add('fix');
    if (Math.abs(y - ly) > 6) { head.classList.toggle('up', y < ly && y > 420); ly = y; }
  }, { passive: true });

  /* поле тестів */
  var wall = $('#testy');
  if (wall) (function () {
    var N = 10370, x = wall.getContext('2d'), cells = [], drawn = 0, spr = {}, cnt = $('[data-count]'), c = 8, vis = false;
    var sprite = function (col, a, d) { var s = document.createElement('canvas'); s.width = s.height = Math.ceil(c * d); var g = s.getContext('2d'), k = c * d * .86 / 95; g.setTransform(k, 0, 0, k, c * d * .1, c * d * .07); g.translate(0, 94); g.globalAlpha = a; g.fillStyle = col; g.fill(new Path2D('M0.88 -40.15C0.39 -40.83 0.53 -41.75 1.21 -42.24L16.18 -53.12C16.86 -53.61 17.78 -53.47 18.28 -52.79L29.59 -37.22C40.7 -55.72 51.82 -74.22 62.93 -92.71C63.37 -93.43 64.27 -93.66 64.99 -93.23L80.85 -83.7C81.57 -83.27 81.8 -82.36 81.36 -81.64C65 -54.4 48.63 -27.17 32.27 0.07C31.72 0.98 30.8 1.02 30.17 0.16L0.88 -40.15Z')); return s; };
    var size = function () {
      var W = wall.clientWidth, H = wall.clientHeight, d = Math.min(devicePixelRatio || 1, 2); if (!W) return; wall.width = W * d; wall.height = H * d;
      var cols = Math.ceil(Math.sqrt(N * W / H)), rows = Math.ceil(N / cols), sd = 11, i; c = W / cols; var ry = H / rows;
      spr.a = sprite('#FFFFFF', .17, d); spr.b = sprite('#00A046', 1, d); spr.c = sprite('#FFFFFF', 1, d); cells = [];
      var hit = document.createElement('canvas').getContext('2d'), P = new Path2D(TICK), k = H * .92 / (TB[3] - TB[1]), ox = W / 2 - (TB[0] + TB[2]) / 2 * k + W * .02, oy = H * .04 - TB[1] * k;
      for (i = 0; i < N; i++) { sd = (sd * 16807) % 2147483647; var cx = (i % cols) * c, cy = Math.floor(i / cols) * ry; cells.push([cx * d, cy * d, (i % cols) / cols * .72 + Math.sin(i / cols / rows * 5) * .07 + sd / 2147483647 * .22, hit.isPointInPath(P, (cx + c / 2 - ox) / k, (cy + ry / 2 - oy) / k)]); }
      cells.sort(function (p, q) { return p[2] - q[2]; }); x.clearRect(0, 0, wall.width, wall.height); cells.forEach(function (p) { x.drawImage(spr.a, p[0], p[1]); }); drawn = 0; fill();
    };
    var fill = function () {
      var r = wall.getBoundingClientRect(), p = still.matches ? 1 : clamp((innerHeight * .82 - r.top) / (r.height * .95), 0, 1), to = Math.round(N * p), s = spr.b.width, i;
      if (to < drawn) for (i = to; i < drawn; i++) { x.clearRect(cells[i][0], cells[i][1], s, s); x.drawImage(spr.a, cells[i][0], cells[i][1]); }
      else for (i = drawn; i < to; i++) x.drawImage(cells[i][3] ? spr.c : spr.b, cells[i][0], cells[i][1]);
      drawn = to; cnt.textContent = qtyf(Math.max(to, 0));
    };
    var qtyf = function (n) { return n.toString().replace(/\B(?=(\d{3})+$)/g, NB); };
    seen(wall, function (v) { vis = v; if (v && (!cells.length || Math.abs(wall.clientWidth * Math.min(devicePixelRatio || 1, 2) - wall.width) > 2)) size(); });
    addEventListener('scroll', function () { if (vis && cells.length) fill(); }, { passive: true });
    addEventListener('resize', function () { if (cells.length && wall.clientWidth) size(); });
  })();

  /* телефон і остання галочка */
  $$('.ph').forEach(function (p) { if (!still.matches) addEventListener('scroll', function () { var r = p.parentNode.getBoundingClientRect(); if (r.height && r.top < innerHeight && r.bottom > 0) p.style.setProperty('--k', (1 - ramp((innerHeight - r.top) / r.height, .25, .95)).toFixed(3)); }, { passive: true }); new IntersectionObserver(function (e) { if (e[0].isIntersecting) p.classList.add('on'); }, { threshold: .35 }).observe(p); });

  /* клавіші натискаються самі, доки людина не візьметься за них */
  var kbs = $('.kb-s');
  if (kbs && !still.matches) (function () {
    var seq = ['ins', 'f9', 'del', 'ins', 'post', 'new'], i = 0, timer = 0, mine = false;
    var stop = function () { mine = true; clearInterval(timer); };
    ['pointerdown', 'keydown', 'focusin'].forEach(function (n) { kbs.addEventListener(n, function (e) { if (e.isTrusted) stop(); }); });
    new IntersectionObserver(function (e) {
      clearInterval(timer); if (!e[0].isIntersecting || mine) return;
      timer = setInterval(function () { var b = $('[data-key=' + seq[i++ % seq.length] + ']', kbs); if (!b || b.disabled || b.hidden) return; b.classList.add('hit'); setTimeout(function () { b.classList.remove('hit'); }, 170); if (kbs.act) kbs.act(b.dataset.key, true); }, 1050);
    }, { threshold: .5 }).observe(kbs);
  })();
  /* ================= нові сторінки ================= */
  /* елементи, що оживають, коли до них дійшли (список звіряється по рядку) */
  $$('[data-seen]').forEach(function (l) {
    var io = new IntersectionObserver(function (e) { e.forEach(function (x) { if (x.isIntersecting) { x.target.classList.add('in'); io.unobserve(x.target); } }); }, { rootMargin: '0px 0px -18% 0px', threshold: .4 });
    (l.children.length ? Array.prototype.slice.call(l.children) : [l]).forEach(function (c) { io.observe(c); });
  });

  /* великі заголовки: літери з тонких і розріджених сходяться в жирні, рядок за рядком */
  var kinetic = function (h) {
    if (h.dataset.kx || !h.offsetWidth || h.children.length) return; h.dataset.kx = 1;
    var t = h.textContent, words = t.split(' '), r = document.createRange(), n = h.firstChild, lines = [], top = null, at = 0;
    words.forEach(function (w) { r.setStart(n, at); r.setEnd(n, at + w.length); var y = Math.round(r.getBoundingClientRect().top); if (top === null || Math.abs(y - top) > 8) { lines.push([]); top = y; } lines[lines.length - 1].push(w); at += w.length + 1; });
    h.textContent = ''; lines.forEach(function (l, i) { var s = el('span', 'ln', l.join(' ')); s.style.setProperty('--l', i); if (i) h.append(' ', el('br')); h.append(s); }); h.classList.add('kx');
    var io = new IntersectionObserver(function (e) { if (e[0].isIntersecting) { h.classList.add('in'); io.disconnect(); setTimeout(function () { h.classList.remove('kx', 'in'); h.textContent = t; }, 1500 + lines.length * 90); } }, { threshold: .35 });
    io.observe(h);
  };
  var kineticAll = function () { if (!still.matches && document.fonts && document.fonts.status === 'loaded') $$('.xl,.film~section .v-h2').forEach(kinetic); };
  if (document.fonts) document.fonts.ready.then(kineticAll);

  /* перехід між сторінками починається там, де натиснули */
  addEventListener('pointerdown', function (e) { var s = document.documentElement.style; s.setProperty('--vx', e.clientX + 'px'); s.setProperty('--vy', e.clientY + 'px'); try { sessionStorage.setItem('vt', e.clientX + ',' + e.clientY); } catch (x) { /* приватний режим */ } }, { passive: true });
  addEventListener('pagereveal', function (e) { if (!e.viewTransition) return; try { var p = (sessionStorage.getItem('vt') || '').split(','); if (p[1]) { document.documentElement.style.setProperty('--vx', p[0] + 'px'); document.documentElement.style.setProperty('--vy', p[1] + 'px'); } } catch (x) { /* приватний режим */ } });

  /* рух угоди: CRM, рахунок, гроші, статус. Число летить цифрами */
  $$('[data-flow]').forEach(function (f) {
    var btn = $('button', f), fly = $('.fl-fly', f), say = $('.skip', f), tm = [], amount = '48 000,00', auto = true, vis = false;
    var set = function (n) { f.dataset.st = n; };
    var send = function (from, to) {
      if (still.matches) return;
      var b = f.getBoundingClientRect(), p = from.getBoundingClientRect(), q = to.getBoundingClientRect();
      amount.split('').forEach(function (c, i) {
        if (c === ' ') return; var s = el('span', '', c); fly.append(s);
        var x0 = p.left - b.left + i * 15, y0 = p.top - b.top + p.height / 2 - 13, x1 = q.left - b.left + 20 + i * 15, y1 = q.top - b.top + q.height / 2 - 13, h = 40 + (i * 37 % 60), d = i * 45;
        var mx = (x0 + x1) / 2 + (i * 53 % 50) - 25, my = (y0 + y1) / 2 - h + (i * 29 % 40);
        s.animate([{ transform: 'translate(' + x0 + 'px,' + y0 + 'px)', opacity: 0 }, { transform: 'translate(' + x0 + 'px,' + y0 + 'px)', opacity: 1, offset: .08 }, { transform: 'translate(' + mx + 'px,' + my + 'px) rotate(' + ((i * 71 % 90) - 45) + 'deg) scale(1.35)', opacity: 1, offset: .5 }, { transform: 'translate(' + x1 + 'px,' + y1 + 'px)', opacity: 1, offset: .92 }, { transform: 'translate(' + x1 + 'px,' + y1 + 'px)', opacity: 0 }], { duration: 1050, delay: d, easing: 'cubic-bezier(.45,0,.2,1)', fill: 'both' }).onfinish = function () { s.remove(); };
      });
    };
    var at = function (ms, fn) { tm.push(setTimeout(fn, still.matches ? 0 : ms)); };
    var run = function () {
      tm.forEach(clearTimeout); tm = []; fly.textContent = ''; btn.disabled = true; set(1);
      send($('[data-a]', f), $('.r1', f)); f.dataset.st = 0; at(60, function () { f.classList.add('go'); });
      $('.s0', f).textContent = 'Виграно'; at(1150, function () { set(1); });
      at(2300, function () { set(2); }); at(3300, function () { send($('.r2 strong', f), $('.r3', f)); });
      at(4450, function () { set(3); }); at(5400, function () { send($('.r3', f), $('.fl-st', f)); });
      at(6500, function () { set(4); $('.s0', f).textContent = 'Переговори'; btn.disabled = false; btn.textContent = 'Показати ще раз'; say.textContent = 'Рахунок створено, оплату знайдено у виписці, угода отримала статус «Оплачено».'; if (auto && vis) at(5200, function () { if (vis && auto) { set(0); at(900, run); } }); });
    };
    set(0); btn.addEventListener('click', function (e) { if (e.isTrusted) auto = false; if (f.dataset.st !== '0') set(0); run(); });
    new IntersectionObserver(function (e) { vis = e[0].isIntersecting; if (vis && auto && !still.matches && !btn.disabled) { set(0); at(700, run); } }, { threshold: .55 }).observe(f);
  });

  /* терези: самі чи з нами */
  var trz = $('#terezy');
  if (trz) (function () {
    var form = $('form', trz), svg = $('svg', trz), NS = 'http://www.w3.org/2000/svg', was = { l: -1, r: -1 };
    var pile = function (g, n, x) { if (was[x] === n) return; was[x] = n; g.textContent = ''; var cx = x === 'l' ? 60 : 460; for (var i = 0; i < n; i++) { var r = document.createElementNS(NS, 'rect'), row = Math.floor(i / 3), inrow = Math.min(3, n - row * 3); r.setAttribute('width', 24); r.setAttribute('height', 20); r.setAttribute('x', cx - inrow * 13 + (i % 3) * 26 + 1); r.setAttribute('y', 157 - row * 22); r.setAttribute('class', 'wt'); r.style.animationDelay = i * 50 + 'ms'; g.append(r); } };
    var V = [['Впораєтеся самі', 'Даних небагато, а час у вас є. Почніть за інструкцією. Якщо десь застрягнете, підключимося погодинно.', 'Почати самостійно', '@pochaty'], ['Можна й так, і так', 'Почніть самі, а перенесення залишків чи з’єднання з CRM віддайте нам. Так дешевше.', 'Порахувати частину роботи', '#koshtorys'], ['Краще з нами', 'Роботи багато, а вільного часу мало. Зробимо все під ключ і закриємо перший місяць разом.', 'Порахувати вартість', '#koshtorys']];
    var links = V.map(function (v) { return v[3] === '@pochaty' ? $('[data-va]', trz).getAttribute('href') : v[3]; });
    var go = function () {
      var g = function (n) { return +$('input[name=q-' + n + ']:checked', form).value; }, left = g('time'), right = g('org') - 1 + g('base') + g('crm') + g('when') + 1, d = right - left, k = d <= 0 ? 0 : d <= 2 ? 1 : 2;
      svg.style.setProperty('--r', clamp(d * 3.4, -13, 13) + 'deg'); pile($('.wl', svg), Math.max(1, left * 2), 'l'); pile($('.wr', svg), right, 'r');
      $('[data-vt]', trz).textContent = V[k][0]; $('[data-vp]', trz).textContent = V[k][1]; var a = $('[data-va]', trz); a.textContent = V[k][2]; a.setAttribute('href', links[k]);
    };
    form.addEventListener('change', go); go();
  })();

  /* кошторис: години × технічна година */
  var est = $('#koshtorys');
  if (est) (function () {
    var form = $('form', est), P = JSON.parse(form.dataset.price), list = $('[data-rows]', est), tot = $('[data-total]', est), shown = 0, raf = 0, prev = '';
    var NAME = { crm: 'З’єднання з CRM', stock: 'Склад', pay: 'Зарплата й кадри', prod: 'Виробництво', server: 'Власний сервер', teach: 'Ще одне навчання' }, SRC = { table: 'Перенесення з таблиць', prog: 'Перенесення з іншої програми' };
    var usd = function (n) { return '$' + Math.round(n).toString().replace(/\B(?=(\d{3})+$)/g, NB); };
    var hrs = function (n) { var a = n % 10, b = n % 100; return n + NB + (a === 1 && b !== 11 ? 'година' : a > 1 && a < 5 && (b < 12 || b > 14) ? 'години' : 'годин'); };
    var val = function (n) { return +$('[data-v=' + n + ']', form).textContent; }, pick = function (n) { return $('input[name=' + n + ']:checked', form).value; };
    var calc = function () {
      var kind = pick('e-kind'), orgs = val('orgs'), users = val('users'), rate = P.rate.filter(function (r) { return users <= r[0]; })[0][1], R = [[kind === 'fop' ? 'База й облік ФОП' : 'База й облік підприємства', P[kind]]];
      if (orgs > 1) R.push(['Ще ' + (orgs - 1) + NB + (orgs === 2 ? 'організація' : orgs < 6 ? 'організації' : 'організацій'), (orgs - 1) * P.more[kind]]);
      var src = pick('e-src'); if (P.src[kind][src]) R.push([SRC[src], P.src[kind][src]]);
      $$('.ops input:checked', form).forEach(function (i) { R.push([NAME[i.name], P.opt[i.name]]); });
      var h = R.reduce(function (a, r) { return a + r[1]; }, 0), sum = h * rate, key = R.map(function (r) { return r.join(); }).join('|') + rate, old = {}; 
      $$('li', list).forEach(function (l) { old[l.dataset.k] = 1; });
      if (key !== prev) { prev = key; list.textContent = ''; R.forEach(function (r) { var l = el('li'); l.dataset.k = r[0]; if (old[r[0]]) l.style.animation = 'none'; l.append(document.createTextNode(r[0]), el('span', '', r[1] + ' × $' + rate), el('b', '', usd(r[1] * rate))); list.append(l); }); }
      $('[data-h]', est).textContent = hrs(h) + ' роботи'; var a = Math.max(1, Math.round(h / 13)), b = Math.max(1, Math.ceil(h / 9));
      $('[data-w]', est).textContent = 'Строк: ' + (a === b ? a : a + '–' + b) + ' ' + (b % 10 === 1 && b % 100 !== 11 ? 'тиждень' : b % 10 > 1 && b % 10 < 5 && (b % 100 < 12 || b % 100 > 14) ? 'тижні' : 'тижнів') + ' від погодження плану';
      cancelAnimationFrame(raf); var from = shown, t0 = performance.now(); shown = sum;
      var f = function (n) { var k = still.matches ? 1 : clamp((n - t0) / 520, 0, 1); tot.textContent = usd(from + (sum - from) * (1 - Math.pow(1 - k, 3))); if (k < 1) raf = requestAnimationFrame(f); }; f(t0);
      var text = 'Вітаю! Цікавить упровадження virno.\n' + (kind === 'fop' ? 'ФОП' : 'ТОВ') + ', організацій: ' + orgs + ', людей: ' + users + '\n' + R.map(function (r) { return r[0].replace(/\u00a0/g, ' ') + ': ' + r[1] + ' год'; }).join('\n') + '\nПопередньо: $' + sum + ', ' + h + ' год. Коли можемо поговорити?';
      $('[data-tg]', est).href = 'https://t.me/krupka_systemer?text=' + encodeURIComponent(text);
    };
    form.addEventListener('change', calc); form.addEventListener('submit', function (e) { e.preventDefault(); });
    form.addEventListener('click', function (e) { var b = e.target.closest('[data-step]'); if (!b) return; var o = $('output', b.parentNode); o.textContent = clamp(+o.textContent + +b.dataset.step, +o.dataset.min, +o.dataset.max); calc(); });
    var PACK = { fop: ['fop', 1, 1, 'zero'], tov: ['tov', 1, 5, 'prog'], grp: ['tov', 3, 15, 'prog'] };
    $$('[data-pack]').forEach(function (a) { a.addEventListener('click', function () { var p = PACK[a.dataset.pack]; $('input[name=e-kind][value=' + p[0] + ']', form).checked = true; $('[data-v=orgs]', form).textContent = p[1]; $('[data-v=users]', form).textContent = p[2]; $('input[name=e-src][value=' + p[3] + ']', form).checked = true; $$('.ops input', form).forEach(function (i) { i.checked = false; }); if (p[2] > 5) $('.ops input[name=pay]', form).checked = true; calc(); }); });
    calc();
  })();

  /* живі блоки статей */
  var wdg = {
    pay: function (w) {
      w.innerHTML = '<label class="big" for="oklad">Оклад на місяць, грн</label><input id="oklad" type="number" inputmode="numeric" min="0" step="100" value="30000"><div class="pay-b" aria-hidden="true"><i></i><i></i><i></i><i></i></div><dl class="kv" aria-live="polite"><div class="big" style="--c:var(--done)"><dt>На руки</dt><dd></dd></div><div style="--c:#2F5D8C"><dt>ПДФО 18 %</dt><dd></dd></div><div style="--c:#8A4B08"><dt>Військовий збір 5 %</dt><dd></dd></div><div style="--c:var(--ink)"><dt>ЄСВ 22 %, понад оклад</dt><dd></dd></div><div class="big"><dt>Витрати підприємства</dt><dd></dd></div></dl><p class="v-small" style="margin-top:14px" data-n></p>';
      var i = $('input', w), d = $$('dd', w), b = $$('.pay-b i', w), n = $('[data-n]', w);
      var go = function () { var g = Math.max(0, Math.min(+i.value || 0, 9999999)) * 100, p = Math.round(g * .18), v = Math.round(g * .05), base = g ? Math.min(Math.max(g, 864700), 17294000) : 0, e = Math.round(base * .22); [g - p - v, p, v, e, g + e].forEach(function (x, k) { d[k].textContent = money(x); }); [g - p - v, p, v, e].forEach(function (x, k) { b[k].style.setProperty('--f', Math.max(x, 1)); }); n.textContent = !g ? '' : g < 864700 ? 'Оклад менший за мінімальну зарплату 8 647 грн, тому на основному місці роботи ЄСВ пораховано з мінімальної.' : g > 17294000 ? 'Оклад більший за межу 172 940 грн, з решти ЄСВ не платять.' : ''; };
      i.addEventListener('input', go); go();
    },
    pn: function (w) {
      w.innerHTML = '<label class="big" for="pn-d">Дата складання накладної</label><input id="pn-d" type="date"><p class="pn-r" aria-live="polite"></p><p data-n></p>';
      var i = $('input', w), t = new Date(), iso = function (d) { return d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0') + '-' + String(d.getDate()).padStart(2, '0'); }; i.value = iso(t);
      var M = ['січня', 'лютого', 'березня', 'квітня', 'травня', 'червня', 'липня', 'серпня', 'вересня', 'жовтня', 'листопада', 'грудня'], W = ['неділя', 'понеділок', 'вівторок', 'середа', 'четвер', 'п’ятниця', 'субота'];
      var go = function () { var p = i.value.split('-').map(Number); if (p.length < 3 || !p[0]) { $('.pn-r', w).textContent = 'Виберіть дату'; $('[data-n]', w).textContent = ''; return; } var e = new Date(p[0], p[1], p[2] <= 15 ? 5 : 18), left = Math.round((e - new Date(t.getFullYear(), t.getMonth(), t.getDate())) / 864e5); $('.pn-r', w).textContent = 'До ' + e.getDate() + NB + M[e.getMonth()] + NB + e.getFullYear(); $('[data-n]', w).textContent = 'Це ' + W[e.getDay()] + '. ' + (left > 1 ? 'Залишилося днів: ' + left + '.' : left === 1 ? 'Залишився один день.' : left === 0 ? 'Це сьогодні.' : 'Строк уже минув.'); };
      i.addEventListener('input', go); go();
    },
    close: function (w) {
      var S = ['Залишки банку й каси збігаються з виписками', 'Чернеток і від’ємних залишків на складі немає', 'Валютні залишки переоцінено', 'Амортизацію нараховано', 'Собівартість пораховано', 'Розрахунки з покупцями й постачальниками звірено', 'Податкові накладні виписано на всі аванси', 'Доходи й витрати закрито на рахунок 79'];
      w.innerHTML = '<ul class="ckl">' + S.map(function (s) { return '<li><label><input type="checkbox"><span class="bx"><svg class="tk" viewBox="' + [TB[0], TB[1], TB[2] - TB[0], TB[3] - TB[1]].join(' ') + '" aria-hidden="true"><path d="' + TICK + '"/></svg></span><span>' + s + '</span></label></li>'; }).join('') + '</ul><p class="end" aria-live="polite"></p>';
      var go = function () { var n = $$('input:checked', w).length; $('.end', w).textContent = n === S.length ? 'Усе вірно. Місяць можна закривати.' : 'Готово ' + n + ' з ' + S.length; }; w.addEventListener('change', go); go();
    },
    stmt: function (w) {
      var R = [['ТОВ «Альфа-Маркет»', 'Оплата за РН-000027', '+411 600,00', 1], ['Банк', 'Комісія за обслуговування', '−210,00', 0], ['ТОВ «Склад Плюс»', 'Оренда складу, листопад', '−32 000,00', 0], ['ФОП Гнатюк І. В.', 'Оплата за РН-000025', '+18 450,00', 1]];
      var T = '<svg class="tk" viewBox="' + [TB[0], TB[1], TB[2] - TB[0], TB[3] - TB[1]].join(' ') + '" aria-hidden="true"><path d="' + TICK + '"/></svg>', ok = function (t) { return '<span class="ok">' + T + t + '</span>'; };
      w.innerHTML = '<ul class="stm">' + R.map(function (r) { return '<li><div><b>' + r[0] + '</b><small>' + r[1] + '</small></div><strong>' + r[2].replace(/ /g, NB) + '</strong><div>' + (r[3] ? ok('Уже в обліку') : '<button class="v-btn" type="button">Створити документ</button>') + '</div></li>'; }).join('') + '</ul><p class="end" aria-live="polite"></p><p class="v-small" style="margin-top:8px">Приклад, дані вигадані.</p>';
      var go = function () { var n = $$('button', w).length; $('.end', w).textContent = n ? 'В обліку ' + (R.length - n) + ' з ' + R.length + ' платежів' : 'Усі платежі в обліку. Усе вірно.'; };
      w.addEventListener('click', function (e) { var b = e.target.closest('button'); if (!b) return; b.parentNode.innerHTML = ok('Документ створено'); go(); }); go();
    },
    move: function (w) {
      var M = ['Січ', 'Лют', 'Бер', 'Кві', 'Тра', 'Чер', 'Лип', 'Сер', 'Вер', 'Жов', 'Лис', 'Гру'], G = ['', '31 січня', '28 або 29 лютого', '31 березня', '30 квітня', '31 травня', '30 червня', '31 липня', '31 серпня', '30 вересня', '31 жовтня', '30 листопада'];
      w.innerHTML = '<div class="mv-m" role="group" aria-label="Перший місяць у новій програмі">' + M.map(function (m, i) { return '<button type="button" aria-pressed="' + (i === 0) + '">' + m + '</button>'; }).join('') + '</div><p class="end" aria-live="polite"></p><p data-n></p>';
      var go = function (i) { $$('button', w).forEach(function (b, k) { b.setAttribute('aria-pressed', k === i); }); $('.end', w).textContent = i ? 'Потрібні залишки на ' + G[i] + ' та обороти з 1 січня' : 'Потрібні лише залишки на 31 грудня'; $('[data-n]', w).textContent = i ? 'Річна звітність рахує весь рік, тому доходи, витрати й рух коштів з початку року теж переносять. Це додаткова таблиця й година звірки.' : 'Найпростіший варіант: рік у новій програмі буде повним, нічого доносити не треба.'; };
      w.addEventListener('click', function (e) { var b = e.target.closest('button'); if (b) go($$('button', w).indexOf(b)); }); go(0);
    }
  };
  $$('.wdg').forEach(function (w) { if (wdg[w.dataset.w]) wdg[w.dataset.w](w); });

  /* фото: ледь помітний рух за прокручуванням */
  if (!still.matches) $$('.sysb').forEach(function (s) { var i = $('img', s); addEventListener('scroll', function () { var r = s.getBoundingClientRect(); if (r.height && r.top < innerHeight && r.bottom > 0) i.style.setProperty('--px', ((r.top / innerHeight) * 4).toFixed(2)); }, { passive: true }); });

  /* заклик у кінці: цифри злітаються, перо пише галочку, біле заливає сліди */
  $$('.fin').forEach(function (s) {
    var svg = $('.fin-t', s), pen = $('.pen', svg), cv = $('.gl', s), field = null, vis = false, T = 0, done = false; if (!pen) return;
    if (still.matches) { pen.style.strokeDashoffset = 0; return; }
    pen.style.strokeDashoffset = 1.02;
    var box = function () { var a = svg.getBoundingClientRect(), b = s.getBoundingClientRect(); return { x: a.left - b.left, y: a.top - b.top, w: a.width, h: a.height }; };
    var start = function () { T = 0; done = false; pen.style.strokeDashoffset = 1.02; svg.classList.remove('hop'); kick(); };
    new IntersectionObserver(function (e) {
      var v = e[0].isIntersecting; if (v === vis) return; vis = v; if (!v) return;
      fontsReady.then(function () { if (!field) { try { field = new Field(cv, { box: box, draw: drawTick, order: tickOrder, max: 3400 }); } catch (x) { field = { ok: false }; } } else if (field.ok && field.w !== cv.clientWidth) field.size(); start(); });
    }, { threshold: .4 }).observe(s);
    svg.addEventListener('click', start);
    frames.push(function (dt) {
      if (!vis || !field || done) return false; T += dt;
      var k = clamp((T - (field.ok ? 1.15 : .2)) / 1.35, 0, 1); pen.style.strokeDashoffset = (1.02 * (1 - (k < .5 ? 2 * k * k : 1 - Math.pow(-2 * k + 2, 2) / 2))).toFixed(4);
      if (field.ok) { field.t = T; field.z += dt; field.flood = [0, 0, 1e5]; field.fade = 1 - ramp(T, 2.3, 2.9); field.draw(); }
      if (T > 2.45) svg.classList.add('hop'); if (T > 3.1) { done = true; return false; } return true;
    });
    addEventListener('resize', function () { if (field && field.ok && s.offsetHeight && field.w !== cv.clientWidth) field.size(); });
  });
  /* ---- демо: запис із програми грає, лише поки його видно; на телефоні його немає ---- */
  document.querySelectorAll('[data-live]').forEach(function (f) {
    var v = f.querySelector('video'), b = f.querySelector('[data-pause]'), seen = false;
    var on = !matchMedia('(prefers-reduced-motion: reduce)').matches;
    function show() { b.textContent = on ? 'Зупинити' : 'Відтворити'; }
    function go() { if (on && seen) { var p = v.play(); if (p) p.catch(function (e) { if (e.name === 'NotAllowedError') { on = false; show(); } }); } else v.pause(); }
    v.controls = false; b.hidden = false; show();
    b.addEventListener('click', function () { on = !on; show(); go(); });
    new IntersectionObserver(function (e) { seen = e[e.length - 1].isIntersecting; go(); }, { threshold: .25 }).observe(v);
  });
})();
