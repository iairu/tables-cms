// TABLES CMS preview bridge. Only preview builds load this file.
//
// It does two things: reloads the page when the draft changes, and, when the
// page sits in the editor's frame, tells the editor which section the user
// points at or clicks and shows the section the editor asks for.
(function () {
  'use strict';

  // Keep the scroll position across a reload, so an edit does not jump the page.
  var scrollKey = 'tables-scroll:' + location.pathname;
  try {
    var saved = sessionStorage.getItem(scrollKey);
    if (saved !== null) {
      sessionStorage.removeItem(scrollKey);
      window.addEventListener('load', function () { window.scrollTo(0, Number(saved)); });
    }
  } catch (error) { /* storage may be off */ }

  // Follow the draft. The static preview build has no event stream; then
  // the connection fails once and is dropped.
  if ('EventSource' in window) {
    var first = null;
    var events = new EventSource('/__tables/events');
    events.addEventListener('revision', function (event) {
      if (first === null) { first = event.data; return; }
      if (event.data !== first) {
        try { sessionStorage.setItem(scrollKey, String(window.scrollY)); } catch (error) { /* ignore */ }
        location.reload();
      }
    });
    events.onerror = function () {
      if (events.readyState === EventSource.CLOSED || first === null) events.close();
    };
  }

  var editor = window.parent !== window ? window.parent : null;
  if (!editor) return;

  function send(message) {
    // The message carries section ids and the page address only, so any
    // parent may read it.
    editor.postMessage(message, '*');
  }

  // A section wrapper has no box of its own; its children have.
  function boxOf(wrapper) {
    var box = null;
    Array.prototype.forEach.call(wrapper.children, function (child) {
      var rect = child.getBoundingClientRect();
      if (!rect.width && !rect.height) return;
      if (!box) { box = { top: rect.top, left: rect.left, right: rect.right, bottom: rect.bottom }; return; }
      box.top = Math.min(box.top, rect.top);
      box.left = Math.min(box.left, rect.left);
      box.right = Math.max(box.right, rect.right);
      box.bottom = Math.max(box.bottom, rect.bottom);
    });
    return box;
  }

  function frame(color) {
    var element = document.createElement('div');
    element.setAttribute('aria-hidden', 'true');
    element.style.cssText = 'position:absolute;z-index:2147483646;pointer-events:none;display:none;' +
      'box-sizing:border-box;border:2px solid ' + color + ';';
    document.body.appendChild(element);
    return element;
  }
  var hoverFrame = frame('rgba(37,99,235,.55)');
  var selectedFrame = frame('#2563eb');
  var selectedId = null;

  function place(element, wrapper) {
    var box = wrapper && boxOf(wrapper);
    if (!box) { element.style.display = 'none'; return; }
    element.style.display = 'block';
    element.style.top = (box.top + window.scrollY) + 'px';
    element.style.left = (box.left + window.scrollX) + 'px';
    element.style.width = (box.right - box.left) + 'px';
    element.style.height = (box.bottom - box.top) + 'px';
  }

  function wrapperOf(target) {
    return target && target.closest ? target.closest('.tables-section') : null;
  }

  function byId(id) {
    var found = null;
    document.querySelectorAll('.tables-section').forEach(function (wrapper) {
      if (wrapper.dataset.sectionId === id) found = wrapper;
    });
    return found;
  }

  document.addEventListener('mouseover', function (event) {
    place(hoverFrame, wrapperOf(event.target));
  });
  document.addEventListener('mouseleave', function () { hoverFrame.style.display = 'none'; });

  document.addEventListener('click', function (event) {
    var link = event.target.closest ? event.target.closest('a[href]') : null;
    if (link) {
      // Links inside the site navigate the preview; anything else opens
      // outside the editor.
      if (link.origin !== location.origin) {
        event.preventDefault();
        window.open(link.href, '_blank', 'noopener');
      }
      return;
    }
    var wrapper = wrapperOf(event.target);
    if (!wrapper) return;
    selectedId = wrapper.dataset.sectionId;
    place(selectedFrame, wrapper);
    send({ type: 'tables:select', id: selectedId, kind: wrapper.dataset.sectionKind });
  });

  window.addEventListener('message', function (event) {
    if (event.source !== editor || !event.data) return;
    if (event.data.type === 'tables:highlight') {
      selectedId = event.data.id || null;
      var wrapper = selectedId ? byId(selectedId) : null;
      place(selectedFrame, wrapper);
      if (wrapper && wrapper.firstElementChild && event.data.scroll !== false) {
        wrapper.firstElementChild.scrollIntoView({ block: 'center', behavior: 'smooth' });
      }
    }
  });

  function refresh() {
    if (selectedId) place(selectedFrame, byId(selectedId));
  }
  window.addEventListener('resize', refresh);
  window.addEventListener('load', refresh);

  send({ type: 'tables:navigated', path: location.pathname, lang: document.documentElement.lang });
})();
