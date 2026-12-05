// TABLES CMS site script. Everything here is an enhancement: the pages read
// and navigate without it.
(function () {
  'use strict';
  var reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  document.documentElement.classList.add('js');

  // Mobile menu.
  var toggle = document.querySelector('.menu-toggle');
  var nav = document.getElementById('site-nav');
  if (toggle && nav) {
    toggle.hidden = false;
    toggle.addEventListener('click', function () {
      var open = toggle.getAttribute('aria-expanded') === 'true';
      toggle.setAttribute('aria-expanded', String(!open));
      nav.classList.toggle('open', !open);
    });
    document.addEventListener('keydown', function (event) {
      if (event.key === 'Escape' && nav.classList.contains('open')) {
        toggle.setAttribute('aria-expanded', 'false');
        nav.classList.remove('open');
        toggle.focus();
      }
    });
  }

  // Carousels: previous and next buttons, and a slow advance that stops while
  // the pointer or the keyboard focus is inside.
  document.querySelectorAll('.carousel').forEach(function (carousel) {
    var track = carousel.querySelector('.carousel-track');
    var items = track ? track.children : [];
    if (!track || items.length < 2) return;
    var paused = false;
    function step(direction) {
      var width = track.clientWidth;
      var index = Math.round(track.scrollLeft / width) + direction;
      if (index >= items.length) index = 0;
      if (index < 0) index = items.length - 1;
      track.scrollTo({ left: index * width, behavior: reducedMotion ? 'auto' : 'smooth' });
    }
    var prev = carousel.querySelector('.carousel-prev');
    var next = carousel.querySelector('.carousel-next');
    if (prev && next) {
      prev.hidden = next.hidden = false;
      prev.addEventListener('click', function () { step(-1); });
      next.addEventListener('click', function () { step(1); });
    }
    ['mouseenter', 'focusin'].forEach(function (name) {
      carousel.addEventListener(name, function () { paused = true; });
    });
    ['mouseleave', 'focusout'].forEach(function (name) {
      carousel.addEventListener(name, function () { paused = false; });
    });
    if (!reducedMotion) {
      setInterval(function () { if (!paused && !document.hidden) step(1); }, 5000);
    }
  });

  // Flies float over the section that follows them, so the overlay takes that
  // section's height.
  function sizeFlies() {
    document.querySelectorAll('.flies').forEach(function (flies) {
      var below = flies.nextElementSibling;
      while (below && below.classList.contains('flies')) below = below.nextElementSibling;
      var overlay = flies.querySelector('.overlay');
      if (below && overlay) overlay.style.height = below.offsetHeight + 'px';
    });
  }
  if (document.querySelector('.flies')) {
    sizeFlies();
    window.addEventListener('resize', sizeFlies);
    window.addEventListener('load', sizeFlies);
  }

  // Background videos play only while they are on screen.
  if ('IntersectionObserver' in window) {
    var observer = new IntersectionObserver(function (entries) {
      entries.forEach(function (entry) {
        if (entry.isIntersecting && !reducedMotion) entry.target.play().catch(function () {});
        else entry.target.pause();
      });
    }, { threshold: 0.1 });
    document.querySelectorAll('video[data-autoplay]').forEach(function (video) {
      observer.observe(video);
    });
  }

  // Search: the index is one file per language, fetched the first time the
  // search opens. Matching ignores case and accents.
  var dialog = document.getElementById('site-search');
  if (dialog && dialog.showModal) {
    var mac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
    document.querySelectorAll('[data-kbd]').forEach(function (k) { k.textContent = mac ? '⌘K' : 'Ctrl K'; });
    var query = dialog.querySelector('input');
    var list = dialog.querySelector('ul');
    var status = dialog.querySelector('[role=status]');
    var index = null, shown = [], active = 0;
    var fold = function (text) {
      return (text || '').normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
    };
    var escape = function (text) {
      return text.replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; });
    };
    function snippet(item, words) {
      var body = item.d || item.b || '';
      var at = -1;
      var folded = fold(body);
      words.forEach(function (word) { if (at < 0) at = folded.indexOf(word); });
      // Folding can change lengths for a few scripts; then the start of the text is shown.
      if (folded.length !== body.length) at = -1;
      var from = Math.max(0, at - 40);
      var text = (from > 0 ? '…' : '') + body.slice(from, from + 140) + (body.length > from + 140 ? '…' : '');
      return escape(text);
    }
    function render() {
      var words = fold(query.value).split(/\s+/).filter(Boolean);
      shown = !index || !words.length ? [] : index.map(function (item) {
        var score = 0;
        for (var i = 0; i < words.length; i++) {
          if (item._t.indexOf(words[i]) >= 0) score += 10;
          else if (item._r.indexOf(words[i]) >= 0) score += 1;
          else return null;
        }
        return { item: item, score: score };
      }).filter(Boolean).sort(function (a, b) { return b.score - a.score; }).slice(0, 20);
      active = 0;
      list.innerHTML = shown.map(function (hit, i) {
        return '<li><a href="' + escape(hit.item.u) + '"' + (i === 0 ? ' aria-selected="true"' : '') + '><strong>' +
          escape(hit.item.t) + '</strong><small>' + snippet(hit.item, words) + '</small></a></li>';
      }).join('') || (words.length && index ? '<li class="none">' + escape(dialog.dataset.none) + '</li>' : '');
      status.textContent = words.length ? String(shown.length) : '';
    }
    function open() {
      if (dialog.open) return;
      dialog.showModal();
      query.select();
      if (!index) {
        fetch(dialog.dataset.index).then(function (r) { return r.json(); }).then(function (items) {
          index = items.map(function (item) {
            item._t = fold(item.t);
            item._r = fold([item.d, item.s, item.b].join(' '));
            return item;
          });
          render();
        }).catch(function () { index = []; });
      }
    }
    document.querySelectorAll('[data-search-open]').forEach(function (button) {
      button.hidden = false;
      button.addEventListener('click', open);
    });
    document.addEventListener('keydown', function (event) {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') { event.preventDefault(); open(); }
    });
    query.addEventListener('input', render);
    query.addEventListener('keydown', function (event) {
      var links = list.querySelectorAll('a');
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault();
        if (!links.length) return;
        links[active].removeAttribute('aria-selected');
        active = (active + (event.key === 'ArrowDown' ? 1 : links.length - 1)) % links.length;
        links[active].setAttribute('aria-selected', 'true');
        links[active].scrollIntoView({ block: 'nearest' });
      } else if (event.key === 'Enter' && links[active]) {
        event.preventDefault();
        location.href = links[active].href;
      }
    });
    dialog.addEventListener('click', function (event) { if (event.target === dialog) dialog.close(); });
  }

  // Filtered galleries: the search box and the chosen tags narrow the cards,
  // and the choice is kept in the address so it can be shared.
  document.querySelectorAll('[data-finder]').forEach(function (finder) {
    var q = finder.querySelector('[data-q]');
    var boxes = Array.prototype.slice.call(finder.querySelectorAll('input[name=tag]'));
    var cards = Array.prototype.slice.call(finder.querySelectorAll('[data-list] > li'));
    var status = finder.querySelector('[data-status]');
    var empty = finder.querySelector('[data-empty]');
    var params = new URLSearchParams(location.search);
    var wanted = params.getAll('tag');
    boxes.forEach(function (box) { box.checked = wanted.indexOf(box.value) >= 0; });
    if (q) q.value = params.get('q') || '';
    function apply(remember) {
      var tags = boxes.filter(function (box) { return box.checked; }).map(function (box) { return box.value; });
      var words = (q ? q.value : '').toLowerCase().split(/\s+/).filter(Boolean);
      var count = 0;
      cards.forEach(function (card) {
        var own = card.dataset.tags ? card.dataset.tags.split('|') : [];
        var text = card.dataset.text || '';
        var match = tags.every(function (tag) { return own.indexOf(tag) >= 0; }) &&
          words.every(function (word) { return text.indexOf(word) >= 0; });
        card.hidden = !match;
        if (match) count++;
      });
      if (status) status.textContent = status.dataset.label + ' ' + count + ' / ' + cards.length;
      if (empty) empty.hidden = count > 0;
      if (remember && history.replaceState) {
        var next = new URLSearchParams();
        tags.forEach(function (tag) { next.append('tag', tag); });
        if (q && q.value) next.set('q', q.value);
        var search = next.toString();
        history.replaceState(null, '', location.pathname + (search ? '?' + search : '') + location.hash);
      }
    }
    boxes.forEach(function (box) { box.addEventListener('change', function () { apply(true); }); });
    if (q) q.addEventListener('input', function () { apply(true); });
    var clear = finder.querySelector('[data-clear]');
    if (clear) clear.addEventListener('click', function () {
      boxes.forEach(function (box) { box.checked = false; });
      if (q) q.value = '';
      apply(true);
    });
    apply(false);
  });

  // Documentation: the heading being read is marked in the list beside it.
  document.querySelectorAll('.doc-toc').forEach(function (toc) {
    var entries = Array.prototype.slice.call(toc.querySelectorAll('a[href^="#"]')).map(function (a) {
      return { a: a, el: document.getElementById(decodeURIComponent(a.hash.slice(1))) };
    }).filter(function (entry) { return entry.el; });
    if (!entries.length) return;
    var waiting = false;
    function mark() {
      waiting = false;
      var current = entries[0];
      entries.forEach(function (entry) {
        if (entry.el.getBoundingClientRect().top - 100 <= 0) current = entry;
      });
      entries.forEach(function (entry) { entry.a.classList.toggle('active', entry === current); });
    }
    function later() { if (!waiting) { waiting = true; requestAnimationFrame(mark); } }
    window.addEventListener('scroll', later, { passive: true });
    window.addEventListener('resize', later, { passive: true });
    mark();
  });
})();
