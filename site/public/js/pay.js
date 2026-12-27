/* virno, оплата пакета (hosting/billing). Без ключа в адресі: вибір пакета й перехід на сторінку
   банку. З ключем (?k=…): стан оплати клієнта, оплата й скасування. */
(function () {
  'use strict';
  var form = document.querySelector('[data-order]'), client = document.querySelector('[data-client]');
  var say = document.querySelector('[data-say]');
  var key = new URLSearchParams(location.search).get('k');
  var busy = false, timer = null;

  function tell(text) { say.textContent = text || ''; say.hidden = !text; if (text) say.focus(); }
  function sum(n) { return String(n).replace(/\B(?=(\d{3})+$)/g, '\u00a0'); }
  function date(t) {
    return new Date(t).toLocaleDateString('uk-UA', {
      day: '2-digit', month: '2-digit', year: 'numeric', timeZone: 'Europe/Kyiv'
    });
  }
  function call(method, body) {
    return fetch('/oplata/api/' + method, body && {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body)
    }).then(function (r) {
      return r.json().then(function (v) {
        if (r.ok) return v;
        var e = new Error(v.error); e.fromServer = !!v.error; throw e;
      });
    });
  }
  function failed(e) {
    tell(e.fromServer ? e.message : 'Оплата зараз не відповідає. Гроші не списано. Спробуйте за хвилину.');
  }
  /* Відповіді банку іноді чекають кілька секунд: друге натискання нічого не робить. */
  function once(button, work) {
    if (busy) return;
    busy = true; button.disabled = true; tell('');
    work().catch(failed).then(function () { busy = false; button.disabled = false; });
  }

  /* Вибір пакета. */
  function chosen() { return form.querySelector('[name=package]:checked'); }
  function place() { return form.querySelector('[name=place]:checked').value; }
  function price() { form.querySelector('[data-sum]').textContent = sum(chosen().dataset[place()]); }
  function filled() {
    var empty = [].slice.call(form.querySelectorAll('.v-field input')).filter(function (i) {
      var bad = !i.value.trim();
      if (bad) i.setAttribute('aria-invalid', 'true'); else i.removeAttribute('aria-invalid');
      return bad;
    });
    if (!empty.length) return true;
    tell('Заповніть поле «' + form.querySelector('[for=' + empty[0].id + ']').textContent + '».');
    empty[0].focus();
    return false;
  }
  function start() {
    var button = form.querySelector('[data-pay]');
    form.addEventListener('change', price);
    price();
    form.addEventListener('submit', function (e) {
      e.preventDefault();
      if (busy || button.disabled || !filled()) return;
      once(button, function () {
        return call('order', {
          package: chosen().value, place: place(), title: form.title.value, contact: form.contact.value
        }).then(function (r) {
          /* «Назад» зі сторінки банку веде до цього самого замовлення, а не до нового. */
          history.replaceState(null, '', '?k=' + r.key);
          location.assign(r.page);
        });
      });
    });
    call('state').then(function (r) {
      button.disabled = !r.on;
      if (!r.on) tell('Оплату на сайті ще не ввімкнено. Напишіть нам у підтримку.');
    }).catch(failed);
  }

  /* Сторінка клієнта. */
  function part(name) { return client.querySelector('[data-' + name + ']'); }
  function text(s) {
    var until = s.paidUntil && date(s.paidUntil);
    switch (s.standing) {
      case 'free': return ['Безкоштовно до ' + date(s.freeUntil), 'Перший платіж спишеться одразу, тож оплачуйте наприкінці цього строку.'];
      case 'waiting': return ['Чекаємо на оплату', 'Якщо ви вже заплатили, зачекайте: сторінка оновиться сама.'];
      case 'active': return [until ? 'Оплачено до ' + until : 'Підписку оформлено', 'Далі гроші списуються щомісяця.'];
      case 'cancelled': return ['Оплачено до ' + until, 'Підписку скасовано, списань більше не буде.'];
      case 'overdue': return ['Списання не пройшло', 'Поповніть картку або оплатіть іншою.'];
      default: return ['Не оплачено', 'Перший платіж спишеться одразу, далі щомісяця.'];
    }
  }
  function closing(s) {
    if (!s.closes || s.standing === 'active') return '';
    return new Date(s.closes) > new Date()
      ? 'Без оплати вхід до бази закриється ' + date(s.closes) + '.'
      : 'Вхід до бази закрито, дані збережено. Після оплати він відкриється.';
  }
  function show(s) {
    var words = text(s);
    client.querySelector('[data-title]').textContent = s.title;
    part('sum').textContent = sum(Math.floor(s.amount / 100));
    part('what').textContent = (s.package ? 'Пакет «' + s.package + '»' : 'virno') + ' ' + s.place + '.';
    part('state').textContent = words[0]; part('hint').textContent = words[1];
    part('closes').textContent = closing(s);
    part('pay').hidden = ['active', 'cancelled'].indexOf(s.standing) >= 0;
    part('cancel').hidden = ['active', 'overdue'].indexOf(s.standing) < 0;
    part('sure').hidden = true;
    form.hidden = true; client.hidden = false;
    clearTimeout(timer);
    if (s.standing === 'waiting') timer = setTimeout(quietly, 12000);
  }
  function read() { return call('state?k=' + encodeURIComponent(key)).then(show); }
  function quietly() {
    if (busy || document.hidden) { timer = setTimeout(quietly, 12000); return; }
    read().catch(function () { timer = setTimeout(quietly, 12000); });
  }
  function open() {
    form.hidden = true;
    part('pay').addEventListener('click', function () {
      once(this, function () {
        return call('pay', { k: key }).then(function (r) { location.assign(r.page); });
      });
    });
    part('cancel').addEventListener('click', function () {
      this.hidden = true; part('sure').hidden = false; part('no').focus();
    });
    part('no').addEventListener('click', function () {
      part('sure').hidden = true; part('cancel').hidden = false; part('cancel').focus();
    });
    part('yes').addEventListener('click', function () {
      once(this, function () { return call('cancel', { k: key }).then(read); });
    });
    read().catch(failed);
  }
  /* Повернулися кнопкою «Назад»: стан міг змінитися. */
  addEventListener('pageshow', function (e) { if (e.persisted) location.reload(); });

  if (key) open(); else start();
})();
