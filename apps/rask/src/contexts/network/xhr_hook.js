// XMLHttpRequest hook (SPEC-0042 section 7). Rask evaluates it as `(<this function>)(leaseMs)`.
// It must never change what the app's requests do: every wrapper calls the original with the
// same arguments and result, and every step of its own is guarded, so a fault only drops a report.
(function (leaseMs) {
  var g = globalThis;
  if (g.__raskNetworkHook) {
    return g.__raskNetworkHook.renew(leaseMs);
  }
  var X = g.XMLHttpRequest;
  if (typeof X !== 'function' || !X.prototype || typeof WeakMap !== 'function') {
    return 'no-xhr';
  }
  var P = X.prototype;
  var MAX = 1048576;
  var TEXTUAL = /json|^text\/|xml|javascript|x-www-form-urlencoded/i;
  var original = {open: P.open, setRequestHeader: P.setRequestHeader, send: P.send};
  var state = new WeakMap();
  var leaseUntil = 0;
  var seq = 0;

  function live() {
    return Date.now() < leaseUntil;
  }

  function seconds() {
    return Date.now() / 1000;
  }

  function report(method, params) {
    try {
      var binding = g.__raskNetwork;
      if (typeof binding === 'function') {
        binding(JSON.stringify({method: method, params: params}));
      }
    } catch (e) {}
  }

  function utf8Length(s) {
    var n = 0;
    for (var i = 0; i < s.length; i++) {
      var c = s.charCodeAt(i);
      if (c < 0x80) {
        n += 1;
      } else if (c < 0x800) {
        n += 2;
      } else if (c >= 0xd800 && c < 0xdc00) {
        n += 4;
        i++;
      } else {
        n += 3;
      }
    }
    return n;
  }

  function cut(s) {
    return s.length > MAX ? s.slice(0, MAX) : s;
  }

  function headersOf(raw) {
    var out = {};
    String(raw || '')
      .split(/\r?\n/)
      .forEach(function (line) {
        var i = line.indexOf(':');
        if (i <= 0) return;
        var name = line.slice(0, i).trim();
        var value = line.slice(i + 1).trim();
        out[name] = name in out ? out[name] + '\n' + value : value;
      });
    return out;
  }

  function postData(body) {
    if (typeof body === 'string') return cut(body);
    if (body && typeof body.getParts === 'function') {
      return cut(
        body
          .getParts()
          .map(function (p) {
            if (typeof p.string === 'string') return p.fieldName + '=' + p.string;
            return p.fieldName + '=<arquivo: ' + (p.name || '') + ', ' + (p.type || '') + '>';
          })
          .join('\n'),
      );
    }
    return undefined;
  }

  function finished(s, at, body) {
    var params = {requestId: s.id, timestamp: at};
    if (body) {
      params.body = body.body;
      params.base64Encoded = body.base64Encoded;
      params.bodySize = body.bodySize;
    }
    report('Network.loadingFinished', params);
  }

  function text(s) {
    return {body: cut(s), base64Encoded: false, bodySize: utf8Length(s)};
  }

  function readBlob(blob, type, s, at) {
    var asText = TEXTUAL.test(type);
    var reader = new FileReader();
    reader.onload = function () {
      try {
        var r = String(reader.result || '');
        if (!asText) r = r.slice(r.indexOf(',') + 1);
        finished(s, at, {body: r, base64Encoded: !asText, bodySize: blob.size});
      } catch (e) {}
    };
    reader.onerror = function () {
      finished(s, at, null);
    };
    var part = blob.size > MAX ? blob.slice(0, MAX) : blob;
    if (asText) reader.readAsText(part);
    else reader.readAsDataURL(part);
  }

  function load(xhr, s) {
    var at = seconds();
    var type = xhr.responseType;
    if (type === '' || type === 'text') return finished(s, at, text(String(xhr.responseText)));
    if (type === 'json') return finished(s, at, text(xhr.response == null ? '' : JSON.stringify(xhr.response)));
    if (type === 'blob' && xhr.response && typeof FileReader === 'function') {
      return readBlob(xhr.response, xhr.getResponseHeader('content-type') || '', s, at);
    }
    finished(s, at, null);
  }

  function failed(s, errorText, canceled) {
    var params = {requestId: s.id, timestamp: seconds(), errorText: errorText};
    if (canceled) params.canceled = true;
    report('Network.loadingFailed', params);
  }

  // Listeners only read the request; the app's own handlers are never replaced.
  function listen(xhr, s) {
    function once(fn) {
      return function () {
        if (!s.id || s.done) return;
        s.done = true;
        try {
          fn();
        } catch (e) {}
      };
    }
    xhr.addEventListener('readystatechange', function () {
      if (!s.id || s.answered || xhr.readyState < 2 || !xhr.status) return;
      s.answered = true;
      try {
        report('Network.responseReceived', {
          requestId: s.id,
          timestamp: seconds(),
          response: {status: xhr.status, headers: headersOf(xhr.getAllResponseHeaders())},
        });
      } catch (e) {}
    });
    xhr.addEventListener('load', once(function () { load(xhr, s); }));
    xhr.addEventListener('error', once(function () { failed(s, ''); }));
    xhr.addEventListener('timeout', once(function () { failed(s, 'Tempo esgotado.'); }));
    xhr.addEventListener('abort', once(function () { failed(s, '', true); }));
  }

  P.open = function (method) {
    var result = original.open.apply(this, arguments);
    if (live()) {
      try {
        state.set(this, {method: String(method).toUpperCase(), url: String(arguments[1]), headers: {}});
      } catch (e) {}
    }
    return result;
  };

  P.setRequestHeader = function (name, value) {
    var result = original.setRequestHeader.apply(this, arguments);
    if (live()) {
      try {
        var s = state.get(this);
        if (s) {
          var key = String(name);
          s.headers[key] = key in s.headers ? s.headers[key] + '\n' + String(value) : String(value);
        }
      } catch (e) {}
    }
    return result;
  };

  P.send = function (body) {
    var s;
    if (live()) {
      try {
        s = state.get(this);
        if (s) listen(this, s);
      } catch (e) {
        s = undefined;
      }
    }
    var result = original.send.apply(this, arguments); // throws to the app unchanged; then nothing is reported
    if (s) {
      try {
        s.id = 'rask-' + ++seq;
        var at = seconds();
        var request = {url: s.url, method: s.method, headers: s.headers};
        var post = postData(body);
        if (post !== undefined) request.postData = post;
        report('Network.requestWillBeSent', {requestId: s.id, wallTime: at, timestamp: at, request: request});
      } catch (e) {}
    }
    return result;
  };

  var hook = {
    renew: function (ms) {
      leaseUntil = Date.now() + ms;
      return 'renewed';
    },
  };
  try {
    Object.defineProperty(g, '__raskNetworkHook', {value: hook, configurable: true});
  } catch (e) {
    g.__raskNetworkHook = hook;
  }
  hook.renew(leaseMs);
  return 'installed';
})
