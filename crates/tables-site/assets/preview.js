// TABLES CMS preview script. Only preview builds load this file.
//
// It reloads the page when the draft changes, keeping the scroll position.
(function () {
  'use strict';

  var scrollKey = 'tables-scroll:' + location.pathname;
  try {
    var saved = sessionStorage.getItem(scrollKey);
    if (saved !== null) {
      sessionStorage.removeItem(scrollKey);
      window.addEventListener('load', function () { window.scrollTo(0, Number(saved)); });
    }
  } catch (error) { /* storage may be off */ }

  // A preview written to a folder has no event stream; the connection then
  // fails once and is dropped.
  if (!('EventSource' in window)) return;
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
})();
