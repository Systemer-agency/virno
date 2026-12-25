/* virno, перша сторінка демо (hosting/demo). Відкриває копію прикладу методом guest.enter і передає
   сеанс програмі через сховище вкладки: engine/app/lib/features/auth/entry_page. */
(function () {
  'use strict';
  var HANDED = 'virno.session', OPENED = 'virno.demo';
  var say = document.querySelector('[data-say]'), back = document.querySelector('[data-back]');
  var buttons = [].slice.call(document.querySelectorAll('[data-company]'));
  var query = new URLSearchParams(location.search), wanted = query.get('company');
  var ready = [], siteKey = null, widget = null, busy = false, answered = null;

  function tell(text) { say.textContent = text || ''; say.hidden = !text; }
  function opened(value) {
    try {
      if (value === undefined) return localStorage.getItem(OPENED);
      if (value === null) localStorage.removeItem(OPENED); else localStorage.setItem(OPENED, value);
    } catch (e) { /* браузер нічого не зберігає: просто не пропонуємо повернутися */ }
    return null;
  }
  function call(method, params) {
    return fetch('/rpc', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: method, params: params })
    }).then(function (r) { return r.json(); }).then(function (r) {
      if (r.error) { var e = new Error(r.error.message); e.fromServer = true; throw e; }
      return r.result;
    });
  }
  function show() {
    buttons.forEach(function (b) { b.disabled = busy || ready.indexOf(b.dataset.company) < 0; });
  }
  function failed(e) {
    busy = false; show();
    tell(e.fromServer ? e.message : 'Демо зараз не відповідає. Спробуйте за хвилину.');
  }

  /* Перевірка, що це людина (Cloudflare Turnstile): лише якщо сервер дав ключ. */
  function check(done) {
    if (!siteKey) { done(undefined); return; }
    answered = done;
    if (widget !== null) { window.turnstile.reset(widget); return; }
    var s = document.createElement('script');
    s.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit';
    s.onload = function () {
      widget = window.turnstile.render(document.querySelector('[data-check]'), {
        sitekey: siteKey, language: 'uk', theme: 'light',
        callback: function (token) { var f = answered; answered = null; if (f) f(token); },
        'error-callback': function () { var f = answered; answered = null; if (f) f(undefined); return true; }
      });
    };
    /* Скрипт перевірки не завантажився: сервер відкриє спільний приклад для перегляду. */
    s.onerror = function () { s.remove(); done(undefined); };
    document.head.appendChild(s);
  }

  function enter(company) {
    if (busy) return;
    busy = true; show(); tell('Готуємо вашу копію…');
    check(function (answer) {
      var params = { company: company };
      if (answer) params.answer = answer;
      call('guest.enter', params).then(function (r) {
        sessionStorage.setItem(HANDED, JSON.stringify(r));
        opened(company);
        if (!r.shared) { location.assign('/login'); return; }
        tell('Зараз вільних копій немає. Можна відкрити спільний приклад: у ньому все видно, але змінювати не можна.');
        back.querySelector('a').textContent = 'Відкрити для перегляду';
        back.hidden = false; busy = false; show();
      }).catch(failed);
    });
  }

  function start() {
    call('auth.status.get', {}).then(function (r) {
      var guest = (r.extensions || {}).guest || {};
      ready = guest.ready || []; siteKey = guest.siteKey || null;
      show();
      var known = buttons.some(function (b) { return b.dataset.company === wanted; });
      if (known && ready.indexOf(wanted) >= 0) { var c = wanted; wanted = null; enter(c); return; }
      if (ready.length < buttons.length) {
        if (known || !ready.length) tell('Демо щойно запустилося й готує приклади. Зачекайте хвилину.');
        setTimeout(start, 3000);
      } else if (!said) tell('');
    }).catch(function () {
      tell('Демо зараз не відповідає. Пробуємо ще раз…');
      setTimeout(start, 5000);
    });
  }

  buttons.forEach(function (b) { b.addEventListener('click', function () { enter(b.dataset.company); }); });
  /* Повернулися кнопкою «Назад»: сторінка лишилася такою, як була перед переходом. */
  addEventListener('pageshow', function (e) { if (e.persisted) location.reload(); });

  var said = query.has('ended');
  if (said || query.has('out')) opened(null);
  if (location.search) history.replaceState(null, '', location.pathname);
  /* Та сама копія ще відкрита: ведемо в неї, а не створюємо нову. */
  if (wanted && opened() === wanted) { location.replace('/login'); return; }
  if (opened()) back.hidden = false;
  if (said) tell('Ваша копія закрилася. Оберіть підприємство, щоб відкрити нову.');
  show();
  start();
})();
