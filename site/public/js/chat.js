/* virno, чат сайту. Без сторонніх бібліотек. Сайт і програма мають спільну адресу, тож скрипта
   Supporter тут немає: розмова відкривається у фреймі з іншої адреси, який не бачить ні сторінки,
   ні входу в програму. Обмін із ним — лише короткі повідомлення postMessage. Доки людина не
   відкрила чат, до Supporter не йде жодного запиту. */
(function () {
  'use strict';
  var ORIGIN = 'https://start.usesupporter.app';
  var ADDRESS = ORIGIN + '/chat/f198cfca-4e74-4837-a635-564feff46d02';
  var TALK = 'virno.chat', WAIT = 8000;
  var full = matchMedia('(max-width:640px),(max-height:500px)');
  var root, launcher, badge, panel, bar, say, late, frame = null;
  var open = false, loaded = false, ready = false, failed = false, timer = 0, opener = null;

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text) e.textContent = text;
    return e;
  }
  function button(cls, text, act) {
    var b = el('button', cls, text);
    b.type = 'button'; b.addEventListener('click', act);
    return b;
  }
  /* Адреса сторінки для команди. Без параметрів: у /oplata/?k=… там ключ клієнта, і хто його має, той
     бачить і скасовує оплату. */
  function here() { return location.origin + location.pathname; }
  function talked(value) {
    try {
      if (value) sessionStorage.setItem(TALK, '1');
      return sessionStorage.getItem(TALK) === '1';
    } catch (e) { return false; /* браузер нічого не зберігає: фрейм створиться з першого натискання */ }
  }
  function tell() {
    if (loaded) frame.contentWindow.postMessage({ source: 'supporter-host', type: 'visible', value: open, page: here() }, ORIGIN);
  }

  /* Поки фрейм мовчить, угорі панелі наша смуга з кнопкою «Закрити»; далі шапку показує сам чат.
     Обидва речення стоять у role=status: їх читає вголос і програма екранного доступу. */
  function state() {
    panel.classList.toggle('on', ready);
    say.textContent = ready ? '' : failed ? 'Чат поки не відповідає. Напишіть нам у Telegram або зателефонуйте.' : 'Відкриваємо чат…';
    late.hidden = ready || !failed;
  }
  function load() {
    if (frame) frame.remove();
    loaded = ready = failed = false;
    frame = el('iframe');
    frame.title = 'Чат virno';
    /* Без allow-top-navigation: фрейм не може перевести сторінку на іншу адресу. */
    frame.setAttribute('sandbox', 'allow-scripts allow-same-origin allow-forms allow-popups allow-popups-to-escape-sandbox allow-downloads');
    frame.allow = 'microphone; clipboard-write';
    /* Не чекаємо на «ready»: згорнутий чат не має встигнути позначити відповіді прочитаними. */
    frame.addEventListener('load', function () { loaded = true; tell(); });
    frame.src = ADDRESS + '#page=' + encodeURIComponent(here());
    panel.insertBefore(frame, panel.lastChild);
    clearTimeout(timer);
    timer = setTimeout(function () { failed = true; state(); }, WAIT);
    state();
  }
  function build() {
    panel = el('section', 'chat-p');
    panel.id = 'chat-virno'; panel.tabIndex = -1;
    panel.setAttribute('role', 'dialog'); panel.setAttribute('aria-label', 'Чат virno');
    bar = el('div', 'chat-h');
    bar.append(el('b', '', 'Запитати про virno'), button('v-link', 'Закрити', hide));
    say = el('p', 'chat-s'); say.setAttribute('role', 'status');
    /* Сторінка чату в новій вкладці може не відповідати так само, тож спершу контакти. Їх беремо з
       підвалу сторінки: на телефоні панель його закриває, а другого місця з номером не треба. */
    late = el('div', 'chat-s');
    var ways = el('p', 'chat-k');
    document.querySelectorAll('.v-footer a[href^="https://t.me/"],.v-footer a[href^="tel:"]').forEach(function (a) {
      ways.append(a.cloneNode(true));
    });
    var tab = el('a', 'v-btn v-btn--s', 'Відкрити в новій вкладці');
    tab.href = ADDRESS + '#page=' + encodeURIComponent(here()); tab.target = '_blank'; tab.rel = 'noopener';
    late.append(ways, tab);
    var foot = el('div', 'chat-n');
    foot.append(el('p', '', 'Повідомлення йдуть у Supporter'), button('v-link', 'Закрити', hide));
    panel.append(bar, say, late, foot);
    root.append(panel);
    launcher.setAttribute('aria-controls', panel.id);
  }

  /* На телефоні панель на весь екран: сторінка під нею не гортається й не ловить фокуса, а висота
     зменшується разом із клавіатурою. */
  function fit() {
    var whole = open && full.matches, v = window.visualViewport;
    document.documentElement.classList.toggle('chat-full', whole);
    [].forEach.call(document.body.children, function (e) { if (e !== root && e.tagName !== 'SCRIPT') e.inert = whole; });
    if (!panel) return;
    if (whole) panel.setAttribute('aria-modal', 'true'); else panel.removeAttribute('aria-modal');
    var keys = whole && v && v.scale === 1;
    panel.style.height = keys ? v.height + 'px' : '';
    panel.style.top = keys ? v.offsetTop + 'px' : '';
  }
  function unread(n) {
    badge.textContent = n > 0 ? String(Math.min(99, n)) : '';
    if (n > 0) badge.prepend(el('span', 'chat-x', ', нових відповідей: '));
  }
  function show(from) {
    if (!panel) build();
    if (!frame || failed) load();
    opener = from; open = true; talked(true); unread(0);
    root.classList.add('open'); launcher.setAttribute('aria-expanded', 'true');
    fit(); tell();
    (ready ? frame : panel).focus({ preventScroll: true });
  }
  function hide() {
    if (!open) return;
    /* Фокус повертаємо, лише якщо він був у чаті, а не далі на сторінці. */
    var back = root.contains(document.activeElement) || document.activeElement === document.body;
    open = false;
    root.classList.remove('open'); launcher.setAttribute('aria-expanded', 'false');
    fit(); tell();
    if (back && opener) opener.focus({ preventScroll: true });
  }

  root = el('div', 'chat');
  launcher = button('chat-b', '', function () { if (open) hide(); else show(launcher); });
  launcher.setAttribute('aria-expanded', 'false'); launcher.setAttribute('aria-haspopup', 'dialog');
  var text = el('span', '', 'Запитати');
  text.append(el('span', 'chat-w', ' про virno'));
  badge = el('span', 'chat-c');
  launcher.append(el('span', 'chat-i'), text, badge);
  root.append(launcher);

  /* Поки внизу екрана місяць і «До демо» (головна) або сума й кнопка оплати (/oplata/), кнопки чату
     немає: вона б їх закрила. */
  var busy = document.querySelector('.rail,#splata');
  if (busy) {
    root.classList.add('away');
    new IntersectionObserver(function (e) {
      root.classList.toggle('away', e[e.length - 1].isIntersecting);
    }, { rootMargin: '-75% 0px 0px' }).observe(busy);
  }
  document.body.append(root);

  /* Посилання на сторінку чату відкривають панель. Нова вкладка й середня кнопка працюють як завжди. */
  document.addEventListener('click', function (e) {
    var a = e.target.closest && e.target.closest('a[data-chat]');
    if (!a || e.defaultPrevented || e.button || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
    e.preventDefault(); show(a);
  });
  document.addEventListener('keydown', function (e) { if (e.key === 'Escape' && open) hide(); });
  full.addEventListener('change', fit);
  if (window.visualViewport) ['resize', 'scroll'].forEach(function (n) {
    visualViewport.addEventListener(n, function () { if (open) fit(); });
  });

  addEventListener('message', function (e) {
    if (!frame || e.origin !== ORIGIN || e.source !== frame.contentWindow) return;
    var m = e.data;
    if (!m || m.source !== 'supporter') return;
    if (m.type === 'ready') {
      var mine = panel.contains(document.activeElement);
      clearTimeout(timer); loaded = ready = true; failed = false; state(); tell();
      if (open && mine) frame.focus({ preventScroll: true });
    } else if (m.type === 'close') hide();
    else if (m.type === 'unread' && !open) unread(Math.floor(m.count) || 0);
  });

  /* У цій вкладці вже говорили: чат чекає згорнутим і рахує нові відповіді. */
  function resume() { if (!frame) { build(); load(); } }
  if (talked()) { if (document.readyState === 'complete') resume(); else addEventListener('load', resume); }
})();
