// TABLES CMS editor.
//
// The page holds no rules of its own: it draws what the API returns and
// sends every edit as one operation to /api/ops.
(function () {
  'use strict';

  var previewOrigin = document.body.dataset.previewOrigin;
  var frame = document.getElementById('preview');
  var project = null;
  var state = null;
  var currentPath = '/';
  var currentTab = 'pages';

  // --- helpers -------------------------------------------------------------

  // Builds an element. Text always goes in as text, never as markup.
  function h(tag, attrs) {
    var element = document.createElement(tag);
    Object.keys(attrs || {}).forEach(function (key) {
      var value = attrs[key];
      if (value === false || value === null || value === undefined) return;
      if (key === 'class') element.className = value;
      else if (key === 'text') element.textContent = value;
      else if (key.slice(0, 2) === 'on') element.addEventListener(key.slice(2), value);
      else if (value === true) element.setAttribute(key, '');
      else element.setAttribute(key, value);
    });
    for (var i = 2; i < arguments.length; i++) {
      var child = arguments[i];
      if (child === null || child === undefined || child === false) continue;
      element.appendChild(typeof child === 'string' ? document.createTextNode(child) : child);
    }
    return element;
  }

  function clear(element) {
    while (element.firstChild) element.removeChild(element.firstChild);
    return element;
  }

  var toastTimer = null;
  function toast(message, isError) {
    var element = document.getElementById('toast');
    element.textContent = message;
    element.className = isError ? 'toast error' : 'toast';
    element.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { element.hidden = true; }, isError ? 7000 : 3000);
  }

  function request(method, path, body, raw) {
    var options = { method: method, headers: {} };
    if (raw) {
      options.headers['content-type'] = 'application/octet-stream';
      options.body = body;
    } else if (body !== undefined) {
      options.headers['content-type'] = 'application/json';
      options.body = JSON.stringify(body);
    }
    return fetch(path, options).then(function (response) {
      return response.json().catch(function () { return {}; }).then(function (data) {
        if (!response.ok) throw new Error(data.error || ('The editor answered ' + response.status + '.'));
        return data;
      });
    });
  }

  function fail(error) {
    toast(error.message || String(error), true);
  }

  // --- data ----------------------------------------------------------------

  function load() {
    return request('GET', '/api/project').then(function (data) {
      project = data.project;
      state = data.state;
      render();
    });
  }

  // Sends a change, then redraws from the server's answer. The preview
  // reloads itself: it follows the draft's revision.
  function change(method, path, body) {
    return request(method, path, body).then(function (data) {
      return load().then(function () { return data.result; });
    });
  }

  function op(operation) {
    return change('POST', '/api/ops', operation);
  }

  // --- preview -------------------------------------------------------------

  function showPreview(path) {
    currentPath = path;
    frame.src = previewOrigin + path;
  }

  window.addEventListener('message', function (event) {
    if (event.origin !== previewOrigin || !event.data) return;
    if (event.data.type === 'tables:navigated') {
      currentPath = event.data.path;
      if (currentTab === 'pages') renderPanel();
    }
  });

  function homePage() {
    var pages = project.pages.filter(function (p) { return p.slug && p.slug !== 'blog'; });
    return pages.filter(function (p) { return p.slug === 'home' || p.slug === 'index'; })[0] || pages[0];
  }

  function pagePath(page) {
    var home = homePage();
    return home && home.id === page.id ? '/' : '/' + page.slug + '/';
  }

  // --- toolbar -------------------------------------------------------------

  function renderToolbar() {
    document.getElementById('project-name').textContent = state.name;
    var status = document.getElementById('status');
    status.textContent = state.unpublishedChanges ? 'Unpublished changes' : 'Everything is published';
    status.className = state.unpublishedChanges ? 'status unpublished' : 'status';
    document.getElementById('undo').disabled = !state.canUndo;
    document.getElementById('redo').disabled = !state.canRedo;
    document.getElementById('publish').disabled = !state.unpublishedChanges || state.problems.length > 0;
    document.getElementById('discard').disabled = !state.unpublishedChanges || !state.publishedAt;
  }

  document.getElementById('undo').addEventListener('click', function () {
    change('POST', '/api/undo').catch(fail);
  });
  document.getElementById('redo').addEventListener('click', function () {
    change('POST', '/api/redo').catch(fail);
  });
  document.getElementById('publish').addEventListener('click', function () {
    change('POST', '/api/publish').then(function (report) {
      toast('Published ' + report.files + ' files to ' + report.folder + '.');
    }).catch(fail);
  });
  document.getElementById('discard').addEventListener('click', function () {
    if (!window.confirm('Go back to the published version? You can undo this.')) return;
    change('POST', '/api/discard').then(function () { toast('Changes discarded.'); }).catch(fail);
  });

  document.querySelectorAll('.devices button').forEach(function (button) {
    button.addEventListener('click', function () {
      document.querySelectorAll('.devices button').forEach(function (other) {
        other.setAttribute('aria-pressed', String(other === button));
      });
      document.getElementById('frame-wrap').dataset.device = button.dataset.device;
    });
  });

  // --- side panel ----------------------------------------------------------

  var tabs = [
    { id: 'pages', label: 'Pages', render: renderPages },
    { id: 'publish', label: 'Publish', render: renderPublish }
  ];

  function renderTabs() {
    var nav = clear(document.getElementById('tabs'));
    tabs.forEach(function (tab) {
      nav.appendChild(h('button', {
        type: 'button',
        'aria-selected': String(tab.id === currentTab),
        text: tab.label,
        onclick: function () { currentTab = tab.id; renderTabs(); renderPanel(); }
      }));
    });
  }

  function renderPanel() {
    var panel = clear(document.getElementById('panel'));
    tabs.filter(function (tab) { return tab.id === currentTab; })[0].render(panel);
  }

  function renderPages(panel) {
    panel.appendChild(h('h2', { text: 'Pages' }));
    var list = h('ul', { class: 'list' });
    project.pages.forEach(function (page) {
      var path = pagePath(page);
      list.appendChild(h('li', { 'aria-current': String(path === currentPath) },
        h('button', {
          type: 'button', class: 'item', title: path,
          onclick: function () { showPreview(path); renderPanel(); }
        }, page.title, ' ', h('span', { class: 'meta', text: path }))
      ));
    });
    panel.appendChild(list);

    var input = h('input', { type: 'text', placeholder: 'New page title', 'aria-label': 'New page title' });
    var add = function () {
      if (!input.value.trim()) return;
      op({ op: 'addPage', title: input.value }).then(function () {
        var page = project.pages[project.pages.length - 1];
        showPreview(pagePath(page));
        renderPanel();
      }).catch(fail);
    };
    input.addEventListener('keydown', function (event) { if (event.key === 'Enter') add(); });
    panel.appendChild(h('div', { class: 'row' }, input, h('button', { type: 'button', text: 'Add', onclick: add })));
  }

  function renderPublish(panel) {
    panel.appendChild(h('h2', { text: 'Publish' }));
    panel.appendChild(h('p', { class: 'hint',
      text: 'The preview shows your draft. Visitors see it only after you publish, which writes the site to ' + state.publishFolder + '.' }));
    if (state.problems.length) {
      panel.appendChild(h('h3', { text: 'Fix before publishing' }));
      var problems = h('ul', { class: 'findings' });
      state.problems.forEach(function (problem) { problems.appendChild(h('li', { class: 'warning', text: problem })); });
      panel.appendChild(problems);
    }
    var changes = h('ul', { class: 'findings' });
    var seo = h('ul', { class: 'findings' });
    panel.appendChild(h('h3', { text: 'Unpublished changes' }));
    panel.appendChild(changes);
    panel.appendChild(h('h3', { text: 'SEO' }));
    panel.appendChild(seo);

    request('GET', '/api/changes').then(function (data) {
      if (!data.items.length) changes.appendChild(h('li', { text: 'None. The published site matches the draft.' }));
      data.items.forEach(function (item) { changes.appendChild(h('li', { text: item })); });
    }).catch(fail);
    request('GET', '/api/seo').then(function (data) {
      if (!data.findings.length) seo.appendChild(h('li', { text: 'No findings.' }));
      data.findings.forEach(function (finding) {
        seo.appendChild(h('li', { class: finding.severity },
          h('span', { class: 'path', text: finding.path || 'Whole site' }), finding.message));
      });
    }).catch(fail);
  }

  function render() {
    renderToolbar();
    renderTabs();
    renderPanel();
  }

  load().then(function () { showPreview('/'); }).catch(fail);
})();
