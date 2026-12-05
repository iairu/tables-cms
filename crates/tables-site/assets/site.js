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
})();
