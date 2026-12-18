/* 立绘邮差 · 前端（Nielsen 十条为骨架：状态可见 / 用户控制 / 错误预防 / 识别而非回忆 …）
   约定：不写模板字符串，全部字符串拼接，方便被嵌进 Tauri 产物。 */
(function () {
  'use strict';

  var TAURI = window.__TAURI__;
  var invoke = TAURI && TAURI.core ? TAURI.core.invoke : function () {
    return Promise.reject(new Error('工具连接失败，请使用打包后的 exe 或 apk 启动'));
  };

  var MAIN_TABLES = ['立ち絵.csv', '立絵.csv', '顔.csv', '顔絵.csv', '立ち絵.xml', '立絵.xml', '顔.xml', '顔絵.xml'];

  // 行内操作 / 右键菜单用的线性图标（静态常量，不含用户输入）
  var SVG_OPEN = '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">';
  var ICON_TRASH = SVG_OPEN + '<path d="M3 6h18"/><path d="M8 6V4.5A1.5 1.5 0 0 1 9.5 3h5A1.5 1.5 0 0 1 16 4.5V6"/><path d="M6 6l.9 13.2A1.8 1.8 0 0 0 8.7 21h6.6a1.8 1.8 0 0 0 1.8-1.8L18 6"/><path d="M10 10.5v6M14 10.5v6"/></svg>';
  var ICON_UNDO = SVG_OPEN + '<path d="M3 8v5h5"/><path d="M3.6 13a8.5 8.5 0 1 1 2.3 5.3"/></svg>';
  var ICON_COPY = SVG_OPEN + '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>';
  var ICON_EYE = SVG_OPEN + '<path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/></svg>';
  var ICON_PLUS = SVG_OPEN + '<path d="M12 5v14M5 12h14"/></svg>';
  var ICON_CLOSE = SVG_OPEN + '<path d="M18 6 6 18M6 6l12 12"/></svg>';
  var ICON_INFO = SVG_OPEN + '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 7.5h.01"/></svg>';
  var ICON_WARN = SVG_OPEN + '<path d="M10.3 3.9 2.4 17.5A1.8 1.8 0 0 0 4 20.2h16a1.8 1.8 0 0 0 1.6-2.7L13.7 3.9a1.9 1.9 0 0 0-3.4 0Z"/><path d="M12 9v4.5M12 17h.01"/></svg>';
  var ICON_CHECK = SVG_OPEN + '<path d="M20 6 9 17l-5-5"/></svg>';
  var ICON_EDIT = SVG_OPEN + '<path d="M4 20h4l10.5-10.5a2.1 2.1 0 0 0-3-3L5 17v3Z"/><path d="M13.5 6.5l3 3"/></svg>';

  var S = {
    platform: 'desktop',
    root: '',
    info: null,
    chars: [],
    sel: null,
    slots: [],
    slotFilter: '',
    slotErr: '',
    seriesSel: -1,        // 立绘差分筛选：-1 = 全部，0 = 原版，1..10 = 填充套
    onlyChosen: false,    // 只看已勾选的格子
    groupAll: null,       // 全部折叠(false) / 全部展开(true) / 跟随默认(null)
    groupOpen: {},        // 用户手动折叠/展开过的分组：種類 → bool
    view: 'left',         // 窄屏标签页：left | slots | right
    logUnread: 0,         // 收起状态下新到的警告/错误数
    pending: [],          // {key, name, b64, meta, rows:[], thumb}
    active: -1,
    size: 360,
    busy: false,
    logs: [],
    lastImport: null,
    result: [],           // 上一批装好的证据卡：{id,charName,thumb,rows,note}
    dragKey: '',          // 正在拖拽的待装图 key
    delMode: false,       // 批量删除模式：勾选表示「要删这一格」
    delSel: [],           // 批量删除模式里选中的行名
    delDeletable: 0,      // 当前可见的可删格子数
    remarks: {},          // 差分号 → 自定义备注（来自 img_index.db）
    remarkSupported: false, // 当前游戏是否支持差分备注（4.981 有 plugins/img_index.db）
    remarkNote: ''
  };

  // 清单行内预览的缓存：键里带 file，换了图自然失效
  var thumbCache = {};
  var slotSeq = 0;
  var openSeq = 0;

  function $(id) { return document.getElementById(id); }
  var el = {};
  ['root-path','root-state','root-hint','cand-wrap','cand-list','char-count','char-search','char-list',
   'drop','file-input','btn-files','btn-detect','btn-open','btn-pick','btn-help','btn-import','btn-pack',
   'btn-undo','btn-clear','slot-list','slot-count','slot-hint','slot-search','slot-all','slot-only-missing',
   'slot-clear','pend-list','pend-count','size-sel','log','log-copy','log-toggle','series-bar',
   'stat-root','stat-chars','stat-plat','stat-tip','toasts','modal','modal-title','modal-body','modal-btns','help','help-body','help-close','busy','busy-text','wc-min','wc-max','wc-close','char-count',
   'card-result','result-list','result-count','result-undo','result-close','chrome',
   'app-body','root-card','root-toggle','root-mini','slot-char','btn-groups-all','btn-only-chosen',
   'btn-undo-top','import-summary','log-panel','log-hide','mtabs','mtab-left','mtab-slots','mtab-right',
   'btn-batch-del','del-bar','del-count','del-bar-tip','del-all','del-none','del-cancel','del-confirm',
   'modal-card','modal-ico','modal-sub','modal-x',
   'btn-about','about','about-close','about-ok'
  ].forEach(function (id) { el[id.replace(/-/g, '_')] = $(id); });

  // ---------------------------------------------------------------- 基础件

  function log(text, kind) {
    S.logs.push({ at: new Date(), text: text, kind: kind || '' });
    if (S.logs.length > 400) S.logs.shift();
    if (isLogCollapsed() && (kind === 'err' || kind === 'warn')) {
      S.logUnread += 1;
      updateLogBtn();
    }
    renderLog();
  }

  function isLogCollapsed() {
    return !el.log_panel || el.log_panel.classList.contains('is-collapsed');
  }

  function updateLogBtn() {
    if (!el.log_toggle) return;
    var open = !isLogCollapsed();
    el.log_toggle.textContent = open ? '收起日志' : (S.logUnread ? '日志 · ' + S.logUnread : '日志');
    el.log_toggle.classList.toggle('has-new', !open && S.logUnread > 0);
    el.log_toggle.setAttribute('aria-expanded', open ? 'true' : 'false');
  }

  function openLog(on) {
    if (!el.log_panel) return;
    el.log_panel.classList.toggle('is-collapsed', !on);
    if (on) {
      S.logUnread = 0;
      el.log.scrollTop = el.log.scrollHeight;
    }
    updateLogBtn();
  }

  function renderLog() {
    if (!el.log) return;
    var frag = document.createDocumentFragment();
    S.logs.slice(-120).forEach(function (item) {
      var line = document.createElement('div');
      line.className = 'log-line ' + (item.kind || '');
      var t = document.createElement('span');
      t.className = 'log-time';
      t.textContent = item.at.toTimeString().slice(0, 8);
      var m = document.createElement('span');
      m.className = 'log-text';
      m.textContent = item.text;
      line.appendChild(t);
      line.appendChild(m);
      frag.appendChild(line);
    });
    el.log.textContent = '';
    el.log.appendChild(frag);
    el.log.scrollTop = el.log.scrollHeight;
  }

  function toast(text, kind, actionLabel, actionFn) {
    var box = document.createElement('div');
    box.className = 'toast ' + (kind || 'ok');
    var span = document.createElement('span');
    span.textContent = text;
    box.appendChild(span);
    if (actionLabel && actionFn) {
      var b = document.createElement('button');
      b.className = 'toast-action';
      b.textContent = actionLabel;
      b.onclick = function () { box.remove(); actionFn(); };
      box.appendChild(b);
    }
    var close = document.createElement('button');
    close.className = 'toast-close';
    close.textContent = '✕';
    close.setAttribute('aria-label', '关闭提示');
    close.onclick = function () { box.remove(); };
    box.appendChild(close);
    el.toasts.appendChild(box);
    while (el.toasts.children.length > 4) el.toasts.removeChild(el.toasts.firstChild);
    setTimeout(function () { if (box.parentNode) box.remove(); }, kind === 'err' || actionLabel ? 9000 : 4200);
  }

  function busy(on, text) {
    el.busy.hidden = !on;
    if (text) el.busy_text.textContent = text;
  }

  // 通用确认/选择框：buttons 为 [{text, value, primary, danger}]，点哪个返回哪个 value。
  // opts：{ tone: 'primary'|'danger'|'warn', icon, subtitle, items:[名字...], itemsTitle, note }
  function choiceBox(title, lines, buttons, opts) {
    opts = opts || {};
    return new Promise(function (resolve) {
      if (!el.modal.hidden) { resolve(null); return; }
      var tone = opts.tone || 'primary';
      if (el.modal_card) el.modal_card.setAttribute('data-tone', tone);
      el.modal_title.textContent = title;
      if (el.modal_sub) {
        el.modal_sub.textContent = opts.subtitle || '';
        el.modal_sub.hidden = !opts.subtitle;
      }
      if (el.modal_ico) el.modal_ico.innerHTML = opts.icon || (tone === 'danger' ? ICON_TRASH : (tone === 'warn' ? ICON_WARN : ICON_INFO));
      el.modal_body.textContent = '';
      (lines || []).forEach(function (t, i) {
        var p = document.createElement('div');
        p.className = i === 0 ? 'modal-msg' : 'modal-line';
        p.textContent = t;
        el.modal_body.appendChild(p);
      });
      if (opts.items && opts.items.length) {
        var lh = document.createElement('div');
        lh.className = 'modal-list-head';
        var lht = document.createElement('span');
        lht.textContent = opts.itemsTitle || '将处理以下格子';
        var lhc = document.createElement('span');
        lhc.className = 'mono';
        lhc.textContent = '共 ' + opts.items.length + ' 个';
        lh.appendChild(lht);
        lh.appendChild(lhc);
        el.modal_body.appendChild(lh);
        var list = document.createElement('div');
        list.className = 'modal-list';
        var max = 80;
        opts.items.slice(0, max).forEach(function (name) {
          var row = document.createElement('div');
          row.className = 'modal-item';
          var nm = document.createElement('span');
          nm.className = 'modal-item-name';
          nm.textContent = name;
          nm.title = name;
          row.appendChild(nm);
          list.appendChild(row);
        });
        if (opts.items.length > max) {
          var more = document.createElement('div');
          more.className = 'modal-item is-more';
          more.textContent = '…… 还有 ' + (opts.items.length - max) + ' 个格子';
          list.appendChild(more);
        }
        el.modal_body.appendChild(list);
      }
      if (opts.note) {
        var note = document.createElement('div');
        note.className = 'modal-note';
        var ni = document.createElement('span');
        ni.className = 'modal-note-ico';
        ni.innerHTML = ICON_INFO;
        var nt = document.createElement('span');
        nt.textContent = opts.note;
        note.appendChild(ni);
        note.appendChild(nt);
        el.modal_body.appendChild(note);
      }
      el.modal_btns.textContent = '';
      var done = null;
      function finish(v) {
        if (done) return;
        done = true;
        el.modal.hidden = true;
        document.removeEventListener('keydown', onKey);
        el.modal.removeEventListener('mousedown', onMask);
        if (el.modal_x) el.modal_x.onclick = null;
        resolve(v);
      }
      function onMask(e) {
        if (e.target === el.modal) finish(null);
      }
      function onKey(e) {
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        if (e.key === 'Escape') { e.preventDefault(); finish(null); return; }
        if (e.key === 'Enter') {
          var tag = (e.target && e.target.tagName) || '';
          if (tag === 'BUTTON') return;
          e.preventDefault();
          var first = buttons.filter(function (b) { return b.primary; })[0] || buttons[0];
          finish(first ? first.value : null);
        }
      }
      buttons.forEach(function (b, i) {
        var btn = document.createElement('button');
        btn.type = 'button';
        var cls = 'btn ';
        if (b.primary) cls += (b.danger || tone === 'danger') ? 'btn-danger' : 'btn-primary';
        else cls += 'btn-soft';
        btn.className = cls;
        btn.textContent = b.text;
        btn.onclick = function () { finish(b.value); };
        el.modal_btns.appendChild(btn);
        if (b.primary) setTimeout(function () { btn.focus(); }, 0);
      });
      if (el.modal_x) el.modal_x.onclick = function () { finish(null); };
      el.modal.addEventListener('mousedown', onMask);
      el.modal.hidden = false;
      document.addEventListener('keydown', onKey);
    });
  }

  function confirmBox(title, lines, okText, opts) {
    opts = opts || {};
    return choiceBox(title, lines, [
      { text: okText || '确定', value: true, primary: true, danger: opts.tone === 'danger' },
      { text: '取消', value: false }
    ], opts);
  }

  // 单行输入框弹窗：用于设置差分备注，返回输入文本；取消返回 null。
  function promptBox(title, lines, opts) {
    opts = opts || {};
    return new Promise(function (resolve) {
      if (!el.modal.hidden) { resolve(null); return; }
      var tone = opts.tone || 'primary';
      if (el.modal_card) el.modal_card.setAttribute('data-tone', tone);
      el.modal_title.textContent = title;
      if (el.modal_sub) {
        el.modal_sub.textContent = opts.subtitle || '';
        el.modal_sub.hidden = !opts.subtitle;
      }
      if (el.modal_ico) el.modal_ico.innerHTML = opts.icon || ICON_EDIT;
      el.modal_body.textContent = '';
      (lines || []).forEach(function (t, i) {
        var p = document.createElement('div');
        p.className = i === 0 ? 'modal-msg' : 'modal-line';
        p.textContent = t;
        el.modal_body.appendChild(p);
      });
      var field = document.createElement('input');
      field.type = 'text';
      field.className = 'modal-input';
      field.value = opts.value || '';
      field.placeholder = opts.placeholder || '';
      field.maxLength = opts.maxLength || 24;
      field.setAttribute('aria-label', title);
      el.modal_body.appendChild(field);
      var counter = document.createElement('div');
      counter.className = 'modal-count mono';
      function syncCount() { counter.textContent = field.value.length + ' / ' + field.maxLength; }
      field.addEventListener('input', syncCount);
      syncCount();
      el.modal_body.appendChild(counter);
      if (opts.note) {
        var note = document.createElement('div');
        note.className = 'modal-note';
        var ni = document.createElement('span');
        ni.className = 'modal-note-ico';
        ni.innerHTML = ICON_INFO;
        var nt = document.createElement('span');
        nt.textContent = opts.note;
        note.appendChild(ni);
        note.appendChild(nt);
        el.modal_body.appendChild(note);
      }
      el.modal_btns.textContent = '';
      var done = null;
      function finish(v) {
        if (done) return;
        done = true;
        el.modal.hidden = true;
        document.removeEventListener('keydown', onKey);
        el.modal.removeEventListener('mousedown', onMask);
        if (el.modal_x) el.modal_x.onclick = null;
        resolve(v);
      }
      function submit() { finish(field.value); }
      function onMask(e) { if (e.target === el.modal) finish(null); }
      function onKey(e) {
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        if (e.key === 'Escape') { e.preventDefault(); finish(null); return; }
        if (e.key === 'Enter') {
          var tag = (e.target && e.target.tagName) || '';
          if (tag === 'BUTTON') return;
          e.preventDefault();
          submit();
        }
      }
      var okBtn = document.createElement('button');
      okBtn.type = 'button';
      okBtn.className = 'btn btn-primary';
      okBtn.textContent = opts.okText || '保存';
      okBtn.onclick = submit;
      var cancelBtn = document.createElement('button');
      cancelBtn.type = 'button';
      cancelBtn.className = 'btn btn-soft';
      cancelBtn.textContent = '取消';
      cancelBtn.onclick = function () { finish(null); };
      el.modal_btns.appendChild(okBtn);
      el.modal_btns.appendChild(cancelBtn);
      if (el.modal_x) el.modal_x.onclick = function () { finish(null); };
      el.modal.addEventListener('mousedown', onMask);
      el.modal.hidden = false;
      document.addEventListener('keydown', onKey);
      setTimeout(function () { field.focus(); field.select(); }, 0);
    });
  }

  // ---------------------------------------------------------------- 立绘清单

  // 勾选状态按「资源名」记：同一个名字可能同时登记在两张表里（引擎后加载的赢），
  // 所以拿它当键，勾一格就是要把这个名字在所有表里的行都接管。
  function uniqueNames(slots) {
    var seen = {};
    var out = [];
    slots.forEach(function (s) { if (!seen[s.name]) { seen[s.name] = true; out.push(s.name); } });
    return out;
  }

  function isMainTable(csv) {
    var base = csv.split('/').pop();
    return MAIN_TABLES.indexOf(base) >= 0;
  }

  function activeItem() {
    if (S.active < 0) return null;
    var p = S.pending[S.active];
    if (!p) return null;
    // 当前正在看的角色与待装图不是同一个角色时，不能拿这张图去套另一个角色的清单
    if (S.sel && p.id !== S.sel.id) return null;
    return p;
  }

  function slotLabel(s) {
    var bits = [];
    bits.push(s.face || '通常');
    if (s.extra) bits.push(s.extra);
    return bits.join(' · ');
  }

  function kindLabel(kind) {
    if (kind === '立絵') return '全身立绘';
    if (kind === '顔絵') return '脸部特写';
    if (kind === 'highres') return '高清全身立绘';
    var m = /^別立ち(\d*)$/.exec(kind || '');
    if (m) return '全身立绘 · 差分' + (m[1] ? m[1] : '1');
    m = /^別顔(\d*)$/.exec(kind || '');
    if (m) return '脸部特写 · 差分' + (m[1] ? m[1] : '1');
    return kind;
  }

  function clothesLabel(c) {
    if (c === '服') return '穿衣';
    if (c === '裸') return '裸体';
    return '特效层';
  }

  // 不能删的行：原版 / 锚点（删了整套差分消失）/ 合成画布。
  function noDeleteReason(s) {
    if (!s) return '';
    if (s.kind === '立絵' || s.kind === '顔絵' || s.kind === 'highres') return '原版行，不能删';
    if (/^(別立ち|別顔)\d*_服_通常_\d+$/.test(s.name || '')) return '差分的锚点行，删了整套差分会消失';
    if (isCanvasSlot(s)) return '合成画布，游戏需要它做立绘合成';
    return '';
  }

  // 蛇版 highres 的「_立ち絵_立ち絵 / _顔絵_顔絵」是纯色画布：
  // ERB 只用它的坐标和尺寸做合成，像素本身不显示。界面上单独标出来，免得当成坏图。
  function isCanvasSlot(s) {
    return !!s && s.kind === 'highres' && /_(立ち絵|顔絵)_\1$/.test(s.name || '');
  }

  // 差分 = 游戏里的一套立绘：0 是原版，1..10 是填充套（種類 別立ち/別顔、別立ち2/別顔2…）
  function seriesLabel(n) {
    if (!n) return '差分0';
    return '差分' + n;
  }

  function seriesList() {
    var seen = {};
    var out = [];
    S.slots.forEach(function (s) {
      var n = s.series || 0;
      if (!seen[n]) { seen[n] = true; out.push(n); }
    });
    out.sort(function (a, b) { return a - b; });
    return out;
  }

  // 当前清单上真正看得到的格子：差分筛选 + 文字筛选（+ 可选「只看已勾」）
  function filteredSlots(ignoreChosen) {
    var rows = S.slots;
    if (S.seriesSel >= 0) {
      rows = rows.filter(function (s) { return (s.series || 0) === S.seriesSel; });
    }
    var filter = S.slotFilter.trim().toLowerCase();
    if (filter) {
      rows = rows.filter(function (s) {
        return (s.name + ' ' + s.kind + ' ' + kindLabel(s.kind) + ' ' + s.face + ' ' + s.extra + ' ' + s.clothes + ' ' + clothesLabel(s.clothes))
          .toLowerCase().indexOf(filter) >= 0;
      });
    }
    if (!ignoreChosen && S.onlyChosen) {
      var it = activeItem();
      if (it) {
        var set = {};
        it.rows.forEach(function (n) { set[n] = true; });
        rows = rows.filter(function (s) { return set[s.name] === true; });
      }
    }
    return rows;
  }

  function visibleSlots() { return filteredSlots(false); }

  // 差分切换条：全部 / 原版 / 填充 1… / 新建我的差分
  function renderSeriesBar() {
    var host = el.series_bar;
    if (!host) return;
    host.textContent = '';
    if (!S.sel || !S.slots.length) { host.hidden = true; return; }
    host.hidden = false;

    var counts = {};
    S.slots.forEach(function (s) { var n = s.series || 0; counts[n] = (counts[n] || 0) + 1; });

    var mkChip = function (value, text) {
      var b = document.createElement('button');
      b.type = 'button';
      b.className = 'chip-btn series-chip' + (S.seriesSel === value ? ' is-on' : '');
      b.dataset.series = String(value);
      b.textContent = text;
      var chipRem = value >= 1 ? (S.remarks[value] || '') : '';
      b.title = value < 0 ? '显示这个角色的全部立绘格子'
        : '只看「' + seriesLabel(value) + '」的格子' + (value >= 1 ? '（右键可复制、删除或设置备注）' : '')
          + (chipRem ? ' · 备注：' + chipRem : '');
      b.onclick = function () {
        if (S.busy) return;
        S.seriesSel = value;
        renderSlots();
      };
      host.appendChild(b);
    };
    mkChip(-1, '全部 ' + S.slots.length);
    seriesList().forEach(function (n) { mkChip(n, seriesLabel(n) + ' ' + counts[n]); });

    // 选中某个差分（1..10）时，给一个显眼的备注入口
    if (S.seriesSel >= 1) {
      var curRem = S.remarks[S.seriesSel] || '';
      var rb = document.createElement('button');
      rb.type = 'button';
      rb.className = 'chip-btn series-remark-btn' + (curRem ? ' has-remark' : '');
      rb.innerHTML = ICON_EDIT + '<span class="remark-label"></span>';
      rb.querySelector('.remark-label').textContent = curRem ? ('备注：' + curRem) : '添加备注';
      rb.title = S.remarkSupported
        ? (curRem ? '修改「' + seriesLabel(S.seriesSel) + '」的备注（游戏里悬停差分时显示）' : '给「' + seriesLabel(S.seriesSel) + '」设置自定义备注（游戏里悬停差分时显示）')
        : (S.remarkNote || '当前游戏版本不支持差分备注');
      rb.onclick = function () { doEditRemark(S.seriesSel); };
      host.appendChild(rb);
    }

    var add = document.createElement('button');
    add.type = 'button';
    add.className = 'btn btn-soft btn-xs series-add';
    add.textContent = '＋ 新建我的差分';
    add.title = '在这个角色身上新建一套属于你的立绘差分（不动原版，可撤销）';
    add.onclick = function () { doCreateSeries(false); };
    host.appendChild(add);

    var all = document.createElement('button');
    all.type = 'button';
    all.className = 'btn btn-ghost btn-xs';
    all.textContent = '给全部角色新建';
    all.title = '每个角色各新建一套差分，尽量放在同一个空位，方便在游戏里统一切换';
    all.onclick = function () { doCreateSeries(true); };
    host.appendChild(all);
  }

  function renderSlots() {
    var host = el.slot_list;
    var prevScroll = host.scrollTop;
    host.textContent = '';
    var item = activeItem();
    if (!item && S.onlyChosen) S.onlyChosen = false;
    renderSeriesBar();
    var rows = visibleSlots();
    if (S.delMode) {
      var visSet = {};
      rows.forEach(function (s) { visSet[s.name] = true; });
      S.delSel = S.delSel.filter(function (n) { return visSet[n] === true; });
    }
    host.classList.toggle('is-del-mode', !!S.delMode);
    S.delDeletable = rows.filter(function (s) { return !noDeleteReason(s); }).length;

    if (el.btn_batch_del) {
      el.btn_batch_del.classList.toggle('is-on', !!S.delMode);
      var bl = el.btn_batch_del.querySelector('.tool-label');
      if (bl) bl.textContent = S.delMode ? '退出删除' : '批量删除';
      el.btn_batch_del.title = S.delMode ? '退出批量删除模式（Esc）' : '批量勾选要删除的格子';
      el.btn_batch_del.disabled = !S.sel || !S.slots.length;
    }
    if (el.slot_all) {
      el.slot_all.disabled = !!S.delMode;
      el.slot_all.title = S.delMode ? '批量删除模式下不可用' : '勾选当前筛选下看得见的全部格子';
    }
    if (el.slot_only_missing) {
      el.slot_only_missing.disabled = !!S.delMode;
      el.slot_only_missing.title = S.delMode ? '批量删除模式下不可用' : '只勾选当前筛选下缺图的格子';
    }
    if (el.slot_clear) {
      el.slot_clear.disabled = !!S.delMode;
      el.slot_clear.title = S.delMode ? '批量删除模式下不可用' : '取消当前图片的全部勾选';
    }

    if (el.slot_char) {
      if (S.sel) {
        el.slot_char.hidden = false;
        el.slot_char.textContent = '#' + S.sel.id + ' ' + S.sel.name;
        el.slot_char.title = '当前角色：#' + S.sel.id + ' ' + S.sel.name;
      } else {
        el.slot_char.hidden = true;
        el.slot_char.textContent = '';
      }
    }
    if (el.btn_only_chosen) {
      el.btn_only_chosen.classList.toggle('is-on', !!S.onlyChosen);
      el.btn_only_chosen.disabled = !item || !!S.delMode;
      el.btn_only_chosen.title = S.delMode ? '批量删除模式下不可用'
        : (item ? '只显示当前图片已经勾选的格子' : '先添加图片，再按已勾选筛选');
    }
    if (el.btn_groups_all) el.btn_groups_all.hidden = !S.sel || !rows.length;

    if (!S.sel) {
      host.appendChild(emptyBlock('先在左边选择一个角色', '这里会列出这个角色登记过的所有立绘格子。'));
      el.slot_count.textContent = '0';
      el.slot_hint.textContent = '先在左边选一个角色。下面会列出这个角色登记过的所有立绘格子。';
      el.slot_hint.title = '';
      renderDelBar();
      return;
    }
    if (S.slotErr && !S.slots.length) {
      host.appendChild(emptyBlock('请重试读取立绘清单', S.slotErr));
      el.slot_count.textContent = '0';
      el.slot_hint.textContent = '读取立绘清单失败：' + S.slotErr;
      el.slot_hint.title = el.slot_hint.textContent;
      renderDelBar();
      return;
    }
    if (!rows.length) {
      if (S.onlyChosen && item && S.slots.length) {
        host.appendChild(emptyBlock('还没有勾选任何格子', '取消「只看已勾」就能看到全部格子；勾选后这里只列出已勾的。'));
      } else {
        host.appendChild(emptyBlock('没有符合条件的格子', '换个筛选词试试，也可能是这个角色本来就没有立绘。'));
      }
      el.slot_count.textContent = '0';
      renderDelBar();
      return;
    }

    var chosen = item ? item.rows : [];
    var chosenSet = {};
    chosen.forEach(function (n) { chosenSet[n] = true; });
    // 同一角色其它待装图已经勾走的格子：标出来，免得以为漏勾
    var claimedByOther = {};
    S.pending.forEach(function (p) {
      if (p === item || (S.sel && p.id !== S.sel.id)) return;
      p.rows.forEach(function (n) { if (!chosenSet[n]) claimedByOther[n] = true; });
    });

    // 分组：種類 → 服装
    var byKind = {};
    rows.forEach(function (s) {
      var k = s.kind || '其它';
      byKind[k] = byKind[k] || {};
      var c = s.clothes || '无';
      byKind[k][c] = byKind[k][c] || [];
      byKind[k][c].push(s);
    });

    var kindList = Object.keys(byKind).sort();
    var kindStats = {};
    var anyChosen = false;
    var hasBaseKind = kindList.some(function (k) { return k === '立絵' || k === '顔絵'; });
    kindList.forEach(function (kind) {
      var total = 0;
      var chosenInKind = 0;
      Object.keys(byKind[kind]).forEach(function (c) {
        total += byKind[kind][c].length;
        byKind[kind][c].forEach(function (s) { if (chosenSet[s.name]) chosenInKind++; });
      });
      kindStats[kind] = { total: total, chosen: chosenInKind };
      if (chosenInKind > 0) anyChosen = true;
    });
    kindList.forEach(function (kind, kindIdx) {
      var clothesMap = byKind[kind];
      var total = kindStats[kind].total;
      var chosenInKind = kindStats[kind].chosen;
      var det = document.createElement('details');
      det.className = 'slot-group';
      det.dataset.kind = kind;
      var delInKind = 0;
      if (S.delMode) rows.forEach(function (s) { if (s.kind === kind && S.delSel.indexOf(s.name) >= 0) delInKind++; });
      var anyDelSel = S.delMode && S.delSel.length > 0;
      var defOpen;
      if (S.groupOpen && S.groupOpen[kind] !== undefined) defOpen = S.groupOpen[kind];
      else if (S.groupAll !== null) defOpen = S.groupAll;
      else if (S.delMode) defOpen = anyDelSel ? delInKind > 0 : (hasBaseKind ? (kind === '立絵' || kind === '顔絵') : kindIdx === 0);
      else if (anyChosen) defOpen = chosenInKind > 0;
      else defOpen = hasBaseKind ? (kind === '立絵' || kind === '顔絵') : kindIdx === 0;
      det.open = defOpen;
      var sum = document.createElement('summary');
      sum.className = 'slot-group-head';
      var name = document.createElement('span');
      name.className = 'slot-group-name';
      name.textContent = kindLabel(kind);
      var cnt = document.createElement('span');
      cnt.className = 'chip';
      cnt.textContent = total + ' 个格子';
      sum.appendChild(name);
      sum.appendChild(cnt);
      if (S.delMode) {
        if (delInKind > 0) {
          var dch = document.createElement('span');
          dch.className = 'slot-group-chosen';
          dch.textContent = '已选 ' + delInKind;
          sum.appendChild(dch);
        }
      } else if (chosenInKind > 0) {
        var ch = document.createElement('span');
        ch.className = 'slot-group-chosen';
        ch.textContent = '已勾 ' + chosenInKind;
        sum.appendChild(ch);
      }
      det.appendChild(sum);
      sum.addEventListener('click', function () { S.groupOpen[kind] = !det.open; });

      Object.keys(clothesMap).sort().forEach(function (c) {
        var sub = document.createElement('div');
        sub.className = 'slot-sub';
        var head = document.createElement('div');
        head.className = 'slot-sub-head';
        var hname = document.createElement('span');
        hname.textContent = clothesLabel(c);
        head.appendChild(hname);
        var groupAllOn = clothesMap[c].length > 0 && clothesMap[c].every(function (s) { return chosenSet[s.name] === true; });
        var bulk = document.createElement('button');
        bulk.type = 'button';
        bulk.className = 'btn btn-ghost btn-xs';
        if (S.delMode) {
          var delNames = clothesMap[c].filter(function (s) { return !noDeleteReason(s); }).map(function (s) { return s.name; });
          var delAllOn = delNames.length > 0 && delNames.every(function (n) { return S.delSel.indexOf(n) >= 0; });
          bulk.textContent = delAllOn ? '取消本组' : '选中本组';
          bulk.disabled = !delNames.length;
          bulk.title = delNames.length ? '把这一组里可删除的格子全部选中或取消' : '这一组没有可删除的格子';
          bulk.onclick = function () { toggleDelGroup(delNames, !delAllOn); };
          sub._delNames = delNames;
        } else {
          bulk.textContent = groupAllOn ? '整组取消' : '整组勾选';
          bulk.onclick = function () { toggleGroup(clothesMap[c], !groupAllOn); };
        }
        head.appendChild(bulk);
        sub.appendChild(head);

        clothesMap[c].forEach(function (s) {
          sub.appendChild(slotRow(s, chosenSet[s.name] === true, claimedByOther[s.name] === true));
        });
        det.appendChild(sub);
      });
      host.appendChild(det);
    });

    host.scrollTop = prevScroll;
    var visibleChosen = 0;
    rows.forEach(function (s) { if (chosenSet[s.name]) visibleChosen++; });
    el.slot_count.textContent = visibleChosen + '/' + rows.length;
    el.slot_count.title = '当前显示中已勾选 / 共显示';
    if (el.btn_groups_all) {
      var anyOpen = Array.prototype.some.call(host.querySelectorAll('details.slot-group'), function (d) { return d.open; });
      el.btn_groups_all.textContent = anyOpen ? '全部折叠' : '全部展开';
    }
    var selRem = S.seriesSel >= 1 ? (S.remarks[S.seriesSel] || '') : '';
    if (S.delMode) {
      el.slot_hint.textContent = '删除模式：点格子勾选要删除的项' + (S.seriesSel >= 0 ? '（当前只看「' + seriesLabel(S.seriesSel) + '」' : '')
        + (selRem ? '，备注：' + selRem : '') + (S.seriesSel >= 0 ? '）' : '')
        + '。原版行、差分锚点行和合成画布不能删。';
    } else if (!item) {
      el.slot_hint.textContent = (S.seriesSel >= 0 ? '正在看：' + seriesLabel(S.seriesSel) + (selRem ? '（备注：' + selRem + '）' : '') + '。' : '')
        + '还没有要安装的图片。先把图片拖到中间的拖图条，再回来勾选要替换的格子。';
    } else {
      el.slot_hint.textContent = '正在编辑：' + item.name + '（勾选的格子会使用这张图）'
        + (S.seriesSel >= 0 ? ' · 当前只看「' + seriesLabel(S.seriesSel) + '」' + (selRem ? '（备注：' + selRem + '）' : '') : '');
    }
    el.slot_hint.title = el.slot_hint.textContent;
    renderDelBar();
  }

  function slotRow(s, checked, claimedElse) {
    var delMode = !!S.delMode;
    var noDel = noDeleteReason(s);
    var selected = delMode && S.delSel.indexOf(s.name) >= 0;
    var wrap = document.createElement('div');
    wrap.className = 'slot-item' + (selected ? ' is-del-sel' : '') + (delMode && noDel ? ' is-del-locked' : '');
    wrap.dataset.name = s.name;
    var row = document.createElement('label');
    row.className = 'slot-row' + (!delMode && checked ? ' is-on' : '');
    var cb = document.createElement('input');
    cb.type = 'checkbox';
    // 普通模式：勾选 = 这张图填充到这一格；批量删除模式：勾选 = 要删这一格
    cb.checked = delMode ? selected : checked;
    if (delMode && noDel) {
      cb.disabled = true;
      cb.title = noDel;
      row.title = noDel;
    }
    cb.onchange = function () {
      if (S.delMode) toggleDelSel(s.name, cb.checked);
      else toggleRow(s.name, cb.checked);
    };
    if (delMode && noDel) {
      row.addEventListener('click', function (ev) {
        ev.preventDefault();
        toast('不能删除：' + noDel, 'warn');
      });
    }
    var main = document.createElement('span');
    main.className = 'slot-main';
    var face = document.createElement('b');
    face.textContent = isCanvasSlot(s)
      ? (s.face === '顔絵' ? '合成画布 · 脸部' : '合成画布 · 全身')
      : slotLabel(s);
    main.appendChild(face);
    var sub = document.createElement('span');
    sub.className = 'slot-sub-text';
    sub.textContent = s.name;
    sub.title = s.name + '  ·  ' + s.file;
    main.appendChild(sub);

    var badges = document.createElement('span');
    badges.className = 'slot-badges';
    badges.appendChild(badge(s.patched ? '已改' : (s.exists ? '有图' : '缺图'),
      s.patched ? 'warn' : (s.exists ? 'ok' : 'bad')));
    if (claimedElse) badges.appendChild(badge('其他图片占用', 'mute'));
    if (isCanvasSlot(s)) {
      var canvasChip = badge('画布', 'mute');
      canvasChip.title = '游戏只用这一格的位置和尺寸合成高清立绘，不显示这块画面';
      badges.appendChild(canvasChip);
    }

    var eye = document.createElement('button');
    eye.type = 'button';
    eye.className = 'slot-prev-btn';
    eye.textContent = '预览';
    eye.title = '预览这一格当前的图片';
    eye.setAttribute('aria-label', '预览这一格：' + s.name);
    eye.setAttribute('aria-expanded', 'false');
    eye.onclick = function (ev) {
      ev.preventDefault();
      ev.stopPropagation();
      togglePreview(s, eye, wrap);
    };

    // 行尾操作区：预览（文字按钮）+ 清除 / 删除（图标按钮），同一行右对齐
    var actions = document.createElement('span');
    actions.className = 'slot-actions';
    actions.appendChild(eye);
    // 已替换过的格子提供「清除」：恢复成游戏原来的图片
    if (s.patched) {
      var clr = document.createElement('button');
      clr.type = 'button';
      clr.className = 'slot-icon-btn slot-clear-btn';
      clr.innerHTML = ICON_UNDO;
      clr.title = '清除：恢复这一格指向游戏原来的图片';
      clr.setAttribute('aria-label', '清除这一格：' + s.name);
      clr.onclick = function (ev) {
        ev.preventDefault();
        ev.stopPropagation();
        if (S.busy) return;
        doEditSlots('clear', S.sel ? S.sel.id : 0, [s.name]);
      };
      actions.appendChild(clr);
    }
    var delBtn = document.createElement('button');
    delBtn.type = 'button';
    delBtn.className = 'slot-icon-btn slot-del-btn';
    delBtn.innerHTML = ICON_TRASH;
    if (noDel) {
      delBtn.disabled = true;
      delBtn.title = noDel;
      delBtn.setAttribute('aria-label', '不能删除：' + s.name + '（' + noDel + '）');
    } else {
      delBtn.title = '删除这一格（会先确认，可撤销）';
      delBtn.setAttribute('aria-label', '删除格子：' + s.name);
      delBtn.onclick = function (ev) {
        ev.preventDefault();
        ev.stopPropagation();
        if (S.busy) return;
        doEditSlots('delete', S.sel ? S.sel.id : 0, [s.name]);
      };
    }
    actions.appendChild(delBtn);
    row.appendChild(cb);
    row.appendChild(main);
    row.appendChild(badges);
    row.appendChild(actions);
    wrap.appendChild(row);
    return wrap;
  }

  // 这个格子当前被哪张待装图片勾走了（优先当前正在编辑的那张）
  function pendingOwnerForSlot(name) {
    var it = activeItem();
    if (it && it.rows.indexOf(name) >= 0) return it;
    for (var i = 0; i < S.pending.length; i++) {
      var p = S.pending[i];
      if ((!S.sel || p.id === S.sel.id) && p.rows.indexOf(name) >= 0) return p;
    }
    return null;
  }

  // 行内预览：点「预览」才取图（不点不花时间），取到的按「表+行名+现在指向的文件」缓存。
  // 如果这一格已经勾了待装图片，预览的是「将要填充的新图」并注明尚未写入游戏。
  async function togglePreview(s, btn, wrap) {
    var old = wrap.querySelector('.slot-prev');
    if (old) {
      old.remove();
      wrap.classList.remove('is-open');
      btn.textContent = '预览';
      btn.classList.remove('is-on');
      btn.setAttribute('aria-expanded', 'false');
      return;
    }
    if (!S.root) { toast('先连接游戏目录', 'warn'); return; }
    var host = document.createElement('div');
    host.className = 'slot-prev is-loading';
    var loading = document.createElement('span');
    loading.className = 'spinner slot-prev-spin';
    loading.setAttribute('aria-hidden', 'true');
    var loadText = document.createElement('span');
    loadText.textContent = '正在读取图片…';
    host.appendChild(loading);
    host.appendChild(loadText);
    wrap.appendChild(host);
    wrap.classList.add('is-open');
    btn.textContent = '收起';
    btn.classList.add('is-on');
    btn.setAttribute('aria-expanded', 'true');
    var owner = pendingOwnerForSlot(s.name);
    if (owner && owner.thumb) {
      host.textContent = '';
      host.classList.remove('is-loading');
      var pimg = document.createElement('img');
      pimg.className = 'slot-prev-img';
      pimg.src = owner.thumb;
      pimg.alt = '';
      host.appendChild(pimg);
      var pmeta = document.createElement('div');
      pmeta.className = 'slot-prev-meta';
      var ptitle = document.createElement('div');
      ptitle.className = 'slot-prev-title is-new';
      ptitle.textContent = '将填充的新图片';
      pmeta.appendChild(ptitle);
      var pnote = document.createElement('div');
      pnote.className = 'slot-prev-note slot-prev-pending';
      pnote.textContent = '还没有写入游戏：点「一键装进游戏」后生效，游戏里当前仍是原图。';
      pmeta.appendChild(pnote);
      var pcap = document.createElement('div');
      pcap.className = 'slot-prev-cap mono';
      pcap.textContent = '画布 ' + (owner.meta ? (owner.meta.out_w + ' × ' + owner.meta.out_h) : (S.size + ' × ' + S.size));
      pmeta.appendChild(pcap);
      var pfile = document.createElement('div');
      pfile.className = 'slot-prev-file mono';
      pfile.textContent = owner.name;
      pfile.title = owner.name;
      pmeta.appendChild(pfile);
      host.appendChild(pmeta);
      return;
    }
    var key = s.csv + '|' + s.name + '|' + s.file;
    try {
      var cached = thumbCache[key];
      var url, isBlank = false;
      if (cached) {
        url = cached.url;
        isBlank = !!cached.blank;
      } else {
        var t = await invoke('slot_preview', { root: S.root, csv: s.csv, name: s.name, boxPx: 120 });
        url = 'data:image/png;base64,' + t.png_b64;
        isBlank = !!t.blank;
        thumbCache[key] = { url: url, blank: isBlank };
      }
      // 读图期间用户可能已经收起或切了角色，这时不要再写回旧的节点
      if (!host.isConnected) return;
      host.textContent = '';
      host.classList.remove('is-loading');
      var canvasSlot = isCanvasSlot(s);
      if (isBlank || canvasSlot) host.classList.add('is-canvas');
      var img = document.createElement('img');
      img.className = 'slot-prev-img';
      img.src = url;
      img.alt = '';
      host.appendChild(img);
      var meta = document.createElement('div');
      meta.className = 'slot-prev-meta';
      var title = document.createElement('div');
      title.className = 'slot-prev-title' + (s.patched ? ' is-new' : '');
      title.textContent = s.patched ? '已替换为新图片' : '游戏原图';
      meta.appendChild(title);
      if (isBlank || canvasSlot) {
        var note = document.createElement('div');
        note.className = 'slot-prev-note';
        note.textContent = '合成画布占位图，游戏不显示。';
        meta.appendChild(note);
      }
      var cap = document.createElement('div');
      cap.className = 'slot-prev-cap mono';
      cap.textContent = '格子尺寸 ' + (s.w || '?') + ' × ' + (s.h || '?');
      meta.appendChild(cap);
      if (s.file) {
        var file = document.createElement('div');
        file.className = 'slot-prev-file mono';
        file.textContent = s.file;
        file.title = s.file;
        meta.appendChild(file);
      }
      host.appendChild(meta);
    } catch (e) {
      if (!host.isConnected) return;
      host.textContent = '读取预览失败：' + e;
      host.classList.remove('is-loading');
      btn.textContent = '预览';
      btn.classList.remove('is-on');
      btn.setAttribute('aria-expanded', 'false');
    }
  }

  function badge(text, kind) {
    var b = document.createElement('span');
    b.className = 'chip ' + (kind || '');
    b.textContent = text;
    return b;
  }

  // 一个立绘格只能由一张待装图接管：当前图勾上时，自动从别的待装图上移走
  function claimRow(name, item) {
    var moved = 0;
    S.pending.forEach(function (p) {
      if (p === item) return;
      var idx = p.rows.indexOf(name);
      if (idx >= 0) { p.rows.splice(idx, 1); moved++; }
    });
    if (item.rows.indexOf(name) < 0) item.rows.push(name);
    return moved;
  }

  function cssEscape(s) {
    return (window.CSS && CSS.escape) ? CSS.escape(s) : (s || '').replace(/["\\]/g, '\\$&');
  }

  // 批量删除模式：勾选 = 选中要删的格子；退出后恢复成普通的填充勾选
  function setDelMode(on) {
    if (S.busy) return;
    S.delMode = !!on;
    S.delSel = [];
    if (S.delMode) S.onlyChosen = false;
    renderSlots();
  }

  function toggleDelSel(name, on) {
    var i = S.delSel.indexOf(name);
    if (on && i < 0) S.delSel.push(name);
    else if (!on && i >= 0) S.delSel.splice(i, 1);
    var node = el.slot_list.querySelector('.slot-item[data-name="' + cssEscape(name) + '"]');
    if (node) {
      node.classList.toggle('is-del-sel', on);
      var cb = node.querySelector('input[type="checkbox"]');
      if (cb) cb.checked = on;
    }
    updateDelGroupButtons();
    renderDelBar();
  }

  function toggleDelGroup(names, on) {
    if (S.busy) return;
    names.forEach(function (n) {
      var i = S.delSel.indexOf(n);
      if (on && i < 0) S.delSel.push(n);
      else if (!on && i >= 0) S.delSel.splice(i, 1);
    });
    renderSlots();
  }

  function updateDelGroupButtons() {
    if (!el.slot_list) return;
    var subs = el.slot_list.querySelectorAll('.slot-sub');
    Array.prototype.forEach.call(subs, function (sub) {
      var names = sub._delNames;
      if (!names) return;
      var btn = sub.querySelector('.slot-sub-head .btn');
      if (!btn) return;
      var allOn = names.length > 0 && names.every(function (n) { return S.delSel.indexOf(n) >= 0; });
      btn.textContent = allOn ? '取消本组' : '选中本组';
    });
  }

  function renderDelBar() {
    if (!el.del_bar) return;
    var show = !!S.delMode && !!S.sel && !!S.slots.length;
    el.del_bar.hidden = !show;
    if (!show) return;
    var n = S.delSel.length;
    el.del_count.textContent = n ? ('已选 ' + n + ' 个格子') : '还没有选中格子';
    el.del_bar_tip.textContent = n ? '确认后会从资源表删除这些登记行，重启游戏生效'
      : '点格子勾选要删除的项（原版行 / 锚点行 / 画布不可删）';
    el.del_all.textContent = '全选可删' + (S.delDeletable ? '（' + S.delDeletable + '）' : '');
    el.del_all.disabled = S.busy || !S.delDeletable || n >= S.delDeletable;
    el.del_none.disabled = S.busy || !n;
    el.del_cancel.disabled = S.busy;
    el.del_confirm.disabled = !n || S.busy;
    el.del_confirm.textContent = n ? ('删除选中（' + n + '）') : '删除选中';
  }

  function delSelectAll() {
    if (S.busy) return;
    var names = visibleSlots().filter(function (s) { return !noDeleteReason(s); }).map(function (s) { return s.name; });
    S.delSel = names;
    renderSlots();
  }

  function delClear() {
    if (S.busy) return;
    S.delSel = [];
    renderSlots();
  }

  function confirmDelSelected() {
    if (S.busy || !S.delMode || !S.delSel.length) return;
    doEditSlots('delete', S.sel ? S.sel.id : 0, S.delSel.slice());
  }

  // 拖拽填充：HTML5 拖放在 Tauri/WebView2（dragDropEnabled）下会被系统接管、网页层收不到事件，
  // 所以用 pointer 事件自己实现。委托 + rAF 节流 + 只切换变化元素上的类，保证流畅。
  function setupSlotDrag() {
    var drag = null;
    var suppressClick = false;
    var THRESH = 6;

    function findItem(x, y) {
      var node = document.elementFromPoint(x, y);
      return node && node.closest ? node.closest('.slot-item') : null;
    }
    function clearOver() {
      if (drag && drag.overEl) {
        drag.overEl.classList.remove('is-drop-target');
        drag.overEl = null;
      }
    }
    function makeGhost(card) {
      var g = document.createElement('div');
      g.className = 'drag-ghost';
      var img = card.querySelector('.pend-thumb img');
      if (img) {
        var im = document.createElement('img');
        im.src = img.src;
        im.alt = '';
        g.appendChild(im);
      }
      var t = document.createElement('span');
      t.textContent = '拖到格子上';
      g.appendChild(t);
      document.body.appendChild(g);
      return g;
    }
    function moveGhost(x, y) {
      if (drag && drag.ghost) {
        drag.ghost.style.transform = 'translate3d(' + (x + 14) + 'px,' + (y + 14) + 'px,0)';
      }
    }
    function autoScroll(y) {
      var box = el.slot_list.getBoundingClientRect();
      if (box.height <= 0) return;
      if (y < box.top + 40) el.slot_list.scrollTop -= 16;
      else if (y > box.bottom - 40) el.slot_list.scrollTop += 16;
    }
    function onMove(ev) {
      if (!drag) return;
      drag.lx = ev.clientX;
      drag.ly = ev.clientY;
      if (!drag.active) {
        if (Math.abs(ev.clientX - drag.sx) < THRESH && Math.abs(ev.clientY - drag.sy) < THRESH) return;
        drag.active = true;
        S.dragKey = drag.key;
        drag.card.classList.add('is-dragging');
        document.body.classList.add('is-dragging-slot');
        drag.ghost = makeGhost(drag.card);
      }
      if (ev.cancelable) ev.preventDefault();
      // 鬼影跟随与命中检测都是常数级开销，直接同步更新；不做 rAF 延迟，保证落点即时
      moveGhost(ev.clientX, ev.clientY);
      autoScroll(ev.clientY);
      var item = findItem(ev.clientX, ev.clientY);
      if (item !== drag.overEl) {
        clearOver();
        if (item) {
          drag.overEl = item;
          item.classList.add('is-drop-target');
        }
      }
    }
    function cleanup() {
      if (!drag) return null;
      var d = drag;
      drag = null;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onCancel);
      if (d.overEl) d.overEl.classList.remove('is-drop-target');
      if (d.ghost && d.ghost.parentNode) d.ghost.parentNode.removeChild(d.ghost);
      d.card.classList.remove('is-dragging');
      document.body.classList.remove('is-dragging-slot');
      S.dragKey = '';
      return d;
    }
    function onUp(ev) {
      if (!drag) return;
      var wasActive = drag.active;
      var item = wasActive ? findItem(ev.clientX, ev.clientY) : null;
      var d = cleanup();
      if (!wasActive) return;
      suppressClick = true;
      // 拖拽结束后的合成 click 不该触发「切换编辑对象」
      setTimeout(function () { suppressClick = false; }, 0);
      if (item) assignByDrag(d.key, item.dataset.name);
    }
    function onCancel() { cleanup(); }

    // 原生拖拽（图片/文字）会抢走指针并触发 pointercancel，拖拽一律走下面的 pointer 事件实现。
    el.pend_list.addEventListener('dragstart', function (ev) { ev.preventDefault(); });
    el.pend_list.addEventListener('pointerdown', function (ev) {
      if (S.busy || S.delMode) return;
      if (ev.pointerType === 'mouse' && ev.button !== 0) return;
      var t = ev.target;
      if (!t || !t.closest) return;
      // 按钮（正在编辑 / 移除）只响应点击，不启动拖拽
      if (t.closest('button, input, select, a, textarea')) return;
      var card = t.closest('.pend');
      if (!card || !card.dataset.key || !el.pend_list.contains(card)) return;
      // 从缩略图、标题、文件名等卡片任意位置按下都算拖拽起点
      drag = {
        key: card.dataset.key, card: card,
        sx: ev.clientX, sy: ev.clientY, lx: ev.clientX, ly: ev.clientY,
        active: false, ghost: null, overEl: null
      };
      window.addEventListener('pointermove', onMove, { passive: false });
      window.addEventListener('pointerup', onUp);
      window.addEventListener('pointercancel', onCancel);
    });
    document.addEventListener('click', function (ev) {
      if (!suppressClick) return;
      suppressClick = false;
      ev.preventDefault();
      ev.stopPropagation();
    }, true);
  }

  // 拖拽指派：只更新受影响的两行 DOM，不整表重绘，保证上千格也流畅。
  function assignByDrag(key, name) {
    if (S.busy || !key || !name) return;
    var idx = -1;
    for (var k = 0; k < S.pending.length; k++) {
      if (S.pending[k].key === key) { idx = k; break; }
    }
    if (idx < 0) return;
    var item = S.pending[idx];
    // 不属于当前角色的图不能指派给这格
    if (S.sel && item.id !== S.sel.id) {
      toast('这张图属于别的角色', 'warn');
      return;
    }
    // 记录变化涉及的行：当前行 + 刚被抢走的行（可能属于别的图）
    var before = {};
    S.pending.forEach(function (p) {
      p.rows.forEach(function (n) { before[n] = p.key; });
    });
    var moved = claimRow(name, item);
    var after = {};
    S.pending.forEach(function (p) {
      p.rows.forEach(function (n) { after[n] = p.key; });
    });
    var affected = {};
    affected[name] = true;
    Object.keys(before).forEach(function (n) { if (before[n] !== after[n]) affected[n] = true; });
    Object.keys(after).forEach(function (n) { if (before[n] !== after[n]) affected[n] = true; });
    var nodes = el.slot_list.querySelectorAll('.slot-item[data-name]');
    Array.prototype.forEach.call(nodes, function (node) {
      var n = node.dataset.name;
      if (!affected[n]) return;
      var on = after[n] === key;
      var cb = node.querySelector('input[type="checkbox"]');
      if (cb) cb.checked = on;
      var row = node.querySelector('.slot-row');
      if (row) row.classList.toggle('is-on', on);
    });
    S.active = idx;
    renderPending();
    renderActions();
    if (moved) log('「' + name + '」已改由这张图片填充', 'warn');
    toast('已填充到「' + name + '」', 'ok');
  }

  function toggleRow(name, on) {
    if (S.busy) { renderSlots(); return; }
    var item = activeItem();
    if (!item) {
      toast('先添加图片，再勾选格子', 'warn');
      renderSlots();
      return;
    }
    if (on) {
      var moved = claimRow(name, item);
      if (moved) log('「' + name + '」已改由这张图片接管，并从另一张待装图片中移除', 'warn');
    } else {
      var i = item.rows.indexOf(name);
      if (i >= 0) item.rows.splice(i, 1);
    }
    renderSlots();
    renderPending();
    renderActions();
  }

  function toggleGroup(slots, on) {
    if (S.busy) { renderSlots(); return; }
    var item = activeItem();
    if (!item) { toast('先添加图片，再勾选格子', 'warn'); renderSlots(); return; }
    var moved = 0;
    slots.forEach(function (s) {
      if (on) {
        moved += claimRow(s.name, item);
      } else {
        var i = item.rows.indexOf(s.name);
        if (i >= 0) item.rows.splice(i, 1);
      }
    });
    if (moved) log('这一组有 ' + moved + ' 个格子改由这张图片接管，并从另一张待装图片中移除', 'warn');
    renderSlots();
    renderPending();
    renderActions();
  }

  function emptyBlock(title, sub) {
    var d = document.createElement('div');
    d.className = 'empty';
    var t = document.createElement('div');
    t.className = 'empty-title';
    t.textContent = title;
    var s = document.createElement('div');
    s.className = 'empty-sub';
    s.textContent = sub;
    d.appendChild(t);
    d.appendChild(s);
    return d;
  }

  // ---------------------------------------------------------------- 角色 / 待装

  function renderChars() {
    var host = el.char_list;
    host.textContent = '';
    var q = (el.char_search.value || '').trim().toLowerCase();
    var list = S.chars.filter(function (c) {
      if (!q) return true;
      return (c.name + ' ' + c.id).toLowerCase().indexOf(q) >= 0;
    });
    el.char_count.textContent = q ? (list.length + '/' + S.chars.length) : String(S.chars.length);
    if (!S.chars.length) {
      host.appendChild(emptyBlock('还没连接游戏', '点上方「自动找游戏」；也可以点「选择…」手动指定目录。'));
      return;
    }
    if (!list.length) {
      host.appendChild(emptyBlock('没有找到匹配的角色', '试试只输入部分角色名，或者直接输入编号。'));
      return;
    }
    var pendingById = {};
    S.pending.forEach(function (p) { pendingById[p.id] = (pendingById[p.id] || 0) + 1; });
    list.forEach(function (c) {
      var row = document.createElement('button');
      row.type = 'button';
      row.className = 'char-row' + (S.sel && S.sel.id === c.id ? ' is-on' : '');
      row.setAttribute('role', 'option');
      var id = document.createElement('span');
      id.className = 'char-id';
      id.textContent = '#' + c.id;
      var nm = document.createElement('span');
      nm.className = 'char-name';
      nm.textContent = c.name;
      row.appendChild(id);
      row.appendChild(nm);
      var n = pendingById[c.id];
      if (n) row.appendChild(badge('待装 ×' + n, 'warn'));
      else if (!c.has_stand && !c.has_face) row.appendChild(badge('没有立绘', 'mute'));
      row.onclick = function () { selectChar(c); };
      host.appendChild(row);
    });
  }

  async function selectChar(c) {
    S.sel = c;
    thumbCache = {};
    S.remarks = {};
    S.remarkSupported = false;
    S.remarkNote = '';
    S.delMode = false;
    S.delSel = [];
    S.delDeletable = 0;
    S.slotErr = '';
    S.slots = [];
    S.slotFilter = '';
    if (el.slot_search) {
      el.slot_search.value = '';
      el.slot_search.hidden = true;
    }
    // 当前编辑的待装图必须属于这个角色；否则换成这个角色的第一张待装图（没有就置空）
    var cur = S.active >= 0 ? S.pending[S.active] : null;
    if (!cur || cur.id !== c.id) {
      S.active = -1;
      for (var k = 0; k < S.pending.length; k++) {
        if (S.pending[k].id === c.id) { S.active = k; break; }
      }
    }
    var seq = ++slotSeq;
    renderChars();
    renderPending();
    renderActions();
    el.slot_list.textContent = '';
    el.slot_list.appendChild(emptyBlock('正在读这个角色的立绘清单…', '第一次读取会稍慢，需要先整理这个角色的立绘清单。'));
    try {
      var slots = await invoke('list_slots', { root: S.root, charId: c.id });
      if (seq !== slotSeq || !S.sel || S.sel.id !== c.id) return;
      S.slots = slots || [];
      try {
        var rem = await invoke('series_remarks', { root: S.root, charId: c.id });
        if (seq !== slotSeq || !S.sel || S.sel.id !== c.id) return;
        var remMap = {};
        ((rem && rem.items) || []).forEach(function (it) { remMap[it.slot] = it.remark; });
        S.remarks = remMap;
        S.remarkSupported = !!(rem && rem.supported);
        S.remarkNote = (rem && rem.note) || '';
      } catch (e2) {
        S.remarks = {};
        S.remarkSupported = false;
        S.remarkNote = '读取差分备注失败：' + e2;
      }
    } catch (e) {
      if (seq !== slotSeq || !S.sel || S.sel.id !== c.id) return;
      S.slots = [];
      S.slotErr = String(e);
      toast('请重试读取立绘清单：' + e, 'err');
      log('请重试读取立绘清单：' + e, 'err');
    }
    // 清单读到了才校对：把已经不存在的行名从待装勾选里剔掉，避免导入时才报错
    if (!S.slotErr) {
      // 当前差分筛选如果这个角色没有，就回到「全部」；有就保留（连着改几个角色的同一套差分时不用反复切）
      if (S.seriesSel >= 0 && !S.slots.some(function (s) { return (s.series || 0) === S.seriesSel; })) {
        S.seriesSel = -1;
      }
      var valid = {};
      S.slots.forEach(function (s) { valid[s.name] = true; });
      S.pending.forEach(function (p) {
        if (p.id === c.id && p.rows.length) {
          var kept = p.rows.filter(function (n) { return valid[n] === true; });
          if (kept.length !== p.rows.length) p.rows = kept;
        }
      });
    }
    renderSlots();
    renderPending();
    renderActions();
    el.slot_search.hidden = !S.slots.length;
    if (isNarrow()) setView('slots');
  }

  // 同一角色已有待装图勾走的行名
  function claimedByChar(charId) {
    var taken = [];
    S.pending.forEach(function (p) {
      if (p.id === charId) p.rows.forEach(function (n) { if (taken.indexOf(n) < 0) taken.push(n); });
    });
    return taken;
  }

  function renderPending() {
    var host = el.pend_list;
    host.textContent = '';
    el.pend_count.textContent = String(S.pending.length);
    if (!S.pending.length) {
      host.appendChild(emptyBlock('还没有添加图片', '把图片拖到中间的拖图条，或点「选图」。同一角色可以添加多张图片，每张分别负责不同的格子。'));
      return;
    }
    S.pending.forEach(function (p, i) {
      var card = document.createElement('div');
      card.className = 'pend' + (i === S.active ? ' is-active' : '');
      card.dataset.key = p.key;
      card.title = '拖到中间的格子上，即可把这张图填充到那个格子';
      card.onclick = function () { activatePending(i); };

      var thumb = document.createElement('div');
      thumb.className = 'pend-thumb';
      if (p.thumb) {
        var img = document.createElement('img');
        img.src = p.thumb;
        img.alt = '';
        img.draggable = false;
        img.setAttribute('draggable', 'false');
        thumb.appendChild(img);
      }

      var body = document.createElement('div');
      body.className = 'pend-body';
      var head = document.createElement('div');
      head.className = 'pend-head';
      var title = document.createElement('span');
      title.className = 'pend-title';
      title.textContent = '#' + p.id + ' ' + (p.charName || ('角色 ' + p.id));
      head.appendChild(title);
      head.appendChild(badge(p.rows.length + ' 个格子', p.rows.length ? 'ok' : 'bad'));
      if (p.meta) head.appendChild(badge(p.meta.out_w + '×' + p.meta.out_h, 'mute'));
      body.appendChild(head);

      var name = document.createElement('div');
      name.className = 'pend-name mono';
      name.textContent = p.name;
      body.appendChild(name);

      var actions = document.createElement('div');
      actions.className = 'pend-actions';
      var edit = document.createElement('button');
      edit.className = 'btn btn-ghost btn-xs';
      edit.textContent = i === S.active ? '正在编辑' : '编辑格子';
      edit.title = '切换到这张图片，并勾选要替换的格子';
      edit.onclick = function (ev) {
        ev.stopPropagation();
        activatePending(i);
        if (isNarrow()) setView('slots');
        else el.slot_list.scrollIntoView({ block: 'nearest' });
      };
      var rm = document.createElement('button');
      rm.className = 'btn btn-ghost btn-xs';
      rm.textContent = '移除';
      rm.title = '把这张图片从待装清单里移除（不影响游戏）';
      rm.onclick = function (ev) {
        ev.stopPropagation();
        if (S.busy) return;
        var wasActive = i === S.active;
        S.pending.splice(i, 1);
        if (S.active > i) S.active -= 1;
        else if (wasActive) S.active = Math.min(i, S.pending.length - 1);
        // 移除后当前激活项必须还属于正在看的角色，否则改成这个角色的第一张（没有就置空）
        if (S.active >= 0 && S.pending[S.active] && S.sel && S.pending[S.active].id !== S.sel.id) {
          S.active = -1;
          for (var k = 0; k < S.pending.length; k++) {
            if (S.pending[k].id === S.sel.id) { S.active = k; break; }
          }
        }
        renderPending(); renderSlots(); renderActions(); renderChars();
      };
      actions.appendChild(edit);
      actions.appendChild(rm);
      body.appendChild(actions);

      card.appendChild(thumb);
      card.appendChild(body);
      host.appendChild(card);
    });
  }

  function activatePending(i) {
    var p = S.pending[i];
    if (!p) return;
    S.active = i;
    if (S.sel && S.sel.id !== p.id) {
      var target = S.chars.filter(function (c) { return c.id === p.id; })[0];
      if (target) {
        renderPending();
        renderActions();
        selectChar(target);
        return;
      }
      // 角色表里已经找不到这个角色：别拿它去套当前角色的清单
      S.sel = null;
      S.slots = [];
      S.slotErr = '';
      S.slotFilter = '';
      if (el.slot_search) { el.slot_search.value = ''; el.slot_search.hidden = true; }
      renderChars();
      renderSlots();
      renderPending();
      renderActions();
      toast('角色列表中找不到 #' + p.id + '，请先刷新角色列表', 'warn');
      return;
    }
    renderSlots();
    renderPending();
    renderActions();
  }

  // ---------------------------------------------------------------- 对照卡（导入后）

  function renderResult() {
    if (!el.card_result) return;
    var host = el.result_list;
    host.textContent = '';
    if (!S.result.length) {
      el.card_result.hidden = true;
      return;
    }
    el.card_result.hidden = false;
    el.result_count.textContent = String(S.result.length);
    S.result.forEach(function (r) {
      var card = document.createElement('div');
      card.className = 'result';
      var thumb = document.createElement('div');
      thumb.className = 'result-thumb';
      if (r.thumb) {
        var img = document.createElement('img');
        img.src = r.thumb;
        img.alt = '';
        thumb.appendChild(img);
      }
      var body = document.createElement('div');
      body.className = 'result-body';
      var head = document.createElement('div');
      head.className = 'result-head';
      var title = document.createElement('span');
      title.className = 'result-title';
      title.textContent = '#' + r.id + ' ' + (r.charName || ('角色 ' + r.id));
      head.appendChild(title);
      head.appendChild(badge(r.rows.length + ' 个格子 · 重启后生效', 'ok'));
      if (r.note) head.appendChild(badge(r.note, 'mute'));
      body.appendChild(head);

      var det = document.createElement('details');
      det.className = 'result-details';
      var sum = document.createElement('summary');
      sum.textContent = '本次替换的格子（' + r.rows.length + '）';
      det.appendChild(sum);
      r.rows.forEach(function (n) {
        var line = document.createElement('div');
        line.className = 'result-row mono';
        line.textContent = n;
        det.appendChild(line);
      });
      body.appendChild(det);

      card.appendChild(thumb);
      card.appendChild(body);
      host.appendChild(card);
    });
  }

  function renderActions() {
    var total = 0;
    S.pending.forEach(function (p) { total += p.rows.length; });
    el.btn_import.disabled = !S.root || !S.pending.length || total === 0;
    if (!S.pending.length) {
      el.btn_import.textContent = '先把图片拖进来';
    } else if (total === 0) {
      el.btn_import.textContent = '还没勾选格子，去中间的清单里选';
    } else {
      el.btn_import.textContent = '一键装进游戏（' + total + ' 个格子）';
    }
    el.btn_undo.disabled = !S.root;
    el.btn_pack.disabled = !S.pending.length;
    el.btn_clear.disabled = !S.pending.length;
    if (el.btn_undo_top) el.btn_undo_top.disabled = !S.root;
    if (el.import_summary) {
      el.import_summary.textContent = S.pending.length
        ? S.pending.length + ' 张图片 · ' + total + ' 个格子 · ' + S.size + 'px'
        : '还没有待装图片';
    }
    // 状态栏下一步提示：永远告诉用户现在该做什么
    var tip = '';
    if (!S.root) tip = '下一步：先连接游戏目录';
    else if (!S.sel) tip = '下一步：在左侧选一个角色';
    else if (!S.slots.length) tip = S.slotErr ? '下一步：重新读取立绘清单' : '下一步：等清单读完，或换个角色';
    else if (!S.pending.length) tip = '下一步：把图片拖到中间上方，或点「选图」';
    else if (total === 0) tip = '下一步：在中间清单里勾选要替换的格子';
    else tip = '可以了：点「一键装进游戏」';
    if (el.stat_tip) el.stat_tip.textContent = tip;
    // 窄屏标签页上的数字
    if (el.mtab_left) el.mtab_left.textContent = String(S.chars.length);
    if (el.mtab_slots) el.mtab_slots.textContent = S.slots.length ? (S.slots.length + '') : '0';
    if (el.mtab_right) el.mtab_right.textContent = String(S.pending.length);
  }

  // ---------------------------------------------------------------- 拖图

  function readAsB64(file) {
    return new Promise(function (resolve) {
      if (file.size > 96 * 1024 * 1024) {
        resolve({ name: file.name, b64: '', err: '文件超过 96MB，请换一张小一点的图片' });
        return;
      }
      var fr = new FileReader();
      fr.onload = function () {
        var s = String(fr.result || '');
        var i = s.indexOf(',');
        resolve({ name: file.name, b64: i >= 0 ? s.slice(i + 1) : '', err: i >= 0 ? '' : '请换个文件再试，当前文件无法读取' });
      };
      fr.onerror = function () { resolve({ name: file.name, b64: '', err: '请换个文件再试，当前文件无法读取' }); };
      fr.readAsDataURL(file);
    });
  }

  async function addImages(list) {
    if (!list || !list.length) return;
    if (S.busy) { toast('正在处理，请等完成后再添加图片', 'warn'); return; }
    if (!S.root) { toast('先选择游戏目录，再添加图片', 'warn'); setRootCollapsed(false); el.root_path.focus(); return; }
    if (!S.sel) {
      toast('先在左边选择一个角色，再添加图片', 'warn');
      if (isNarrow()) setView('left');
      el.char_search.focus();
      return;
    }
    var target = S.sel;
    var added = 0;
    S.busy = true;
    busy(true, '正在读取图片…');
    try {
      for (var i = 0; i < list.length; i++) {
        var f = list[i];
        if (f.err || !f.b64) {
          toast('请检查文件「' + f.name + '」：' + (f.err || '请检查图片是否完整、格式是否受支持'), 'err');
          log('请检查图片「' + f.name + '」：' + (f.err || '请检查图片是否完整、格式是否受支持'), 'err');
          continue;
        }
        var meta = null;
        try {
          meta = await invoke('preview', { b64: f.b64, size: Number(S.size) });
        } catch (e) {
          toast('请换张图片，「' + f.name + '」无法解码：' + e, 'err');
          log('请检查图片「' + f.name + '」：' + e, 'err');
          continue;
        }
        var item = {
          key: String(Date.now()) + '_' + i,
          id: target.id,
          charName: target.name,
          name: f.name,
          b64: f.b64,
          meta: meta,
          thumb: meta && meta.png_b64 ? 'data:image/png;base64,' + meta.png_b64 : '',
          rows: []
        };
        S.pending.push(item);
        S.active = S.pending.length - 1;
        added++;
        log('已加入清单：' + target.name + '（' + f.name + '，' + meta.src_w + '×' + meta.src_h + '）', 'ok');
      }
      // 图片按名字猜用途不可靠（微信时间戳等），不再预勾；由用户手动勾选格子。
    } finally {
      S.busy = false;
      busy(false);
    }
    if (added) {
      if (S.slotErr) toast('已添加 ' + added + ' 张图片，但立绘清单没读到，请重试', 'warn');
      else toast('已添加 ' + added + ' 张图片，请在清单里勾选要替换的格子', 'ok');
      setView('slots');
    }
    renderPending(); renderSlots(); renderActions(); renderChars();
  }

  // ---------------------------------------------------------------- 动作

  // 画布尺寸改了：把待装清单的预览也按新尺寸重算，保持「看到的就是要装的」
  async function resizePending() {
    if (S.busy || !S.pending.length) return;
    S.busy = true;
    busy(true, '正在按新尺寸重新生成预览…');
    try {
      for (var i = 0; i < S.pending.length; i++) {
        var p = S.pending[i];
        try {
          var meta = await invoke('preview', { b64: p.b64, size: Number(S.size) });
          p.meta = meta;
          p.thumb = meta && meta.png_b64 ? 'data:image/png;base64,' + meta.png_b64 : p.thumb;
        } catch (e) {
          log('「' + p.name + '」重新生成预览失败，先保留旧预览：' + e, 'warn');
        }
      }
    } finally {
      S.busy = false;
      busy(false);
    }
    renderPending();
    renderActions();
  }

  async function doImport() {
    if (S.busy || !el.modal.hidden) return;
    if (!S.root) { toast('先选择游戏目录，再导入图片', 'warn'); return; }
    var items = S.pending.filter(function (p) { return p.rows.length; });
    if (!items.length) { toast('还没勾选格子，请在中间的清单里勾选', 'warn'); return; }
    // 快照：确认框打开期间用户改勾选 / 加图，都不影响这次实际提交的内容
    var snap = items.map(function (p) { return { p: p, rows: p.rows.slice() }; });
    // 同一格被两张图勾了（正常操作会被 claimRow 拦住，这里做最后防线）
    var seenRows = {};
    var dupRows = [];
    snap.forEach(function (x) {
      x.rows.forEach(function (n) {
        if (seenRows[n]) { if (dupRows.indexOf(n) < 0) dupRows.push(n); }
        else seenRows[n] = true;
      });
    });
    if (dupRows.length) {
      toast('这些格子被多张图片同时选中：' + dupRows.slice(0, 3).join('、') + (dupRows.length > 3 ? ' 等' : '') + '，请取消其中一张的勾选', 'err');
      return;
    }
    var totalRows = snap.reduce(function (a, x) { return a + x.rows.length; }, 0);
    // 角色按 id 去重：同一角色拖了多张图时只列一次
    var roleNames = [];
    snap.forEach(function (x) {
      var label = '#' + x.p.id + ' ' + x.p.charName;
      if (roleNames.indexOf(label) < 0) roleNames.push(label);
    });
    var ok = await confirmBox('确认导入', [
      '角色：' + roleNames.join('、'),
      '将替换 ' + totalRows + ' 个立绘格子（没勾选的不会改动）',
      '画布尺寸：' + S.size + 'px'
    ], '开始导入', {
      tone: 'primary',
      icon: ICON_CHECK,
      subtitle: '共 ' + snap.length + ' 张图片 · ' + totalRows + ' 个格子',
      note: '原表会先备份到 游戏目录\\_立绘邮差\\backup\\，需要时可以撤销'
    });
    if (!ok) return;
    if (S.busy) return;

    S.busy = true;
    busy(true, '正在处理图片并更新立绘清单…');
    el.btn_import.disabled = true;
    el.btn_import.textContent = '正在安装…';
    log('开始导入 ' + snap.length + ' 张图片，共 ' + totalRows + ' 个格子，画布尺寸 ' + S.size + 'px…');
    try {
      var rep = await invoke('import_portraits', {
        root: S.root,
        items: snap.map(function (x) {
          return {
            id: x.p.id,
            name: x.p.charName,
            image_b64: x.p.b64,
            face_b64: null,
            selection: { kinds: [], clothes: [], faces: [], names: x.rows }
          };
        }),
        size: Number(S.size),
        useStandAsFace: true
      });
      var per = rep.per_char || [];
      per.forEach(function (r) {
        log('结果 #' + r.id + ' ' + r.name + ' — ' + r.note, r.ok ? 'ok' : 'err');
      });
      log('已写入 ' + rep.done + ' 张图片，更新 ' + rep.rows + ' 行；备份位置：' + rep.backup_dir, 'ok');
      log('导入完成后，请关闭游戏再重新打开，立绘才会更新', 'ok');
      (rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
      if (rep.committed) {
        var okCards = [];
        var failItems = [];
        snap.forEach(function (x, idx) {
          var r = per[idx];
          if (r && r.ok) {
            okCards.push({ id: x.p.id, charName: x.p.charName, thumb: x.p.thumb, rows: x.rows.slice(), note: r.note || '' });
          } else {
            failItems.push(x.p);
          }
        });
        if (okCards.length) {
          S.result = okCards;
          // 成功的从待装清单移除，失败的留着改一改就能重试，不会把成功的再导一遍
          S.pending = failItems;
          S.active = S.pending.length ? 0 : -1;
        }
        if (failItems.length) {
          toast('有 ' + failItems.length + ' 张图片没有导入成功，请查看日志中的失败项', 'err', '查看日志', function () {
            openLog(true);
          });
        } else {
          var bdir = S.root.replace(/[\\/]+$/, '') + '\\' + (rep.backup_dir || '_立绘邮差\\backup').replace(/\//g, '\\');
          toast('已导入，重启游戏后就能看到', 'ok', '打开备份目录', function () {
            invoke('open_root', { root: bdir }).catch(function () {});
          });
        }
        S.lastImport = rep;
        renderResult();
        await reloadChars();
        if (S.sel) await selectChar(S.sel);
        await refreshScanInfo();
      } else {
        // 没真正落盘（全失败，或写表失败但已保留撤销记录）：不能当成装好了
        S.lastImport = rep;
        toast('导入未完成，请查看日志中的错误提示', 'err', '查看日志', function () {
          openLog(true);
        });
      }
    } catch (e) {
      log('请查看日志并处理后重试导入：' + e, 'err');
      toast('请查看日志并处理后重试导入：' + e, 'err', '重试', doImport);
    } finally {
      S.busy = false;
      busy(false);
      renderPending(); renderSlots(); renderActions();
    }
  }

  // 清除/删除已装好的格子。清除=恢复指向原版图；删除=从资源表删掉登记行。
  async function doEditSlots(mode, charId, names) {
    if (S.busy) return;
    if (!S.root) { toast('请先选择游戏目录', 'warn'); return; }
    if (!names || !names.length) return;
    var isClear = mode === 'clear';
    var roleSub = (S.sel && S.sel.id === charId) ? ('#' + S.sel.id + ' ' + S.sel.name) : '';
    var delTitle = names.length > 1 ? ('删除 ' + names.length + ' 个格子') : '删除格子';
    var ok = await confirmBox(isClear ? '清除格子' : delTitle, isClear ? [
      '把这些格子恢复成游戏原来的图片，不动其它格子。'
    ] : [
      '从资源表里删除这些格子的登记行。',
      '游戏里这几格会变成缺图；特效格被删后不再显示对应特效。'
    ], isClear ? '清除' : '删除', {
      tone: isClear ? 'primary' : 'danger',
      icon: isClear ? ICON_UNDO : ICON_TRASH,
      subtitle: roleSub,
      items: names,
      itemsTitle: isClear ? '将恢复原图的格子' : '将删除的登记行',
      note: isClear ? '只恢复这些格子，不动其它格子 · 修改前自动备份，可以撤销'
        : '原版行、差分锚点行和合成画布不会被删 · 修改前自动备份，可以撤销'
    });
    if (!ok) return;
    if (S.busy) return;
    S.busy = true;
    busy(true, isClear ? '正在恢复原版图片…' : '正在删除登记行…');
    try {
      var rep = await invoke('edit_slots', { root: S.root, charId: charId, names: names, mode: mode });
      if (!rep || rep.ok === false) {
        log(isClear ? '清除未完成：' : '删除未完成：' + ((rep && rep.notes && rep.notes[0]) || '请查看日志'), 'err');
        (rep && rep.notes || []).forEach(function (n) { log('· ' + n, 'err'); });
        toast('没有改动任何格子，请查看日志', 'err');
        return;
      }
      (rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
      log((isClear ? '已清除 ' : '已删除 ') + rep.rows + ' 个格子；重启游戏后生效', 'ok');
      toast((isClear ? '已清除 ' : '已删除 ') + rep.rows + ' 个格子，重启游戏后生效', 'ok', '撤销', doUndo);
      if (S.delMode) { S.delMode = false; S.delSel = []; }
      S.result = [];
      renderResult();
      await reloadChars();
      if (S.sel) await selectChar(S.sel);
      await refreshScanInfo();
    } catch (e) {
      log('请查看日志并重试：' + e, 'err');
      toast('请查看日志并重试：' + e, 'err', '重试', function () { doEditSlots(mode, charId, names); });
    } finally {
      S.busy = false;
      busy(false);
      renderActions();
    }
  }

  async function doUndo() {
    if (S.busy) return;
    if (!S.root) { toast('请先选择游戏目录', 'warn'); return; }
    S.busy = true;
    busy(true, '正在恢复资源表…');
    try {
      var rep = await invoke('undo_import', { root: S.root });
      if (rep && rep.ok === false) {
        log('部分恢复失败：已恢复 ' + rep.done + ' 份表', 'err');
        (rep.notes || []).forEach(function (n) { log('· ' + n, 'err'); });
        toast('恢复未完成，请查看日志中的提示，处理后可以重试', 'err');
        return;
      }
      S.result = [];
      renderResult();
      log('已恢复 ' + rep.done + ' 份表，并删除本次导入的图片；重启游戏后即可恢复原样', 'ok');
      (rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
      toast('恢复完成，重启游戏后就会恢复原样', 'ok');
      await reloadChars();
      if (S.sel) await selectChar(S.sel);
      await refreshScanInfo();
    } catch (e) {
      log('请查看日志并重试撤销：' + e, 'err');
      toast('请查看日志并重试撤销：' + e, 'err', '重试', doUndo);
    } finally {
      S.busy = false;
      busy(false);
      renderActions();
    }
  }

  async function doPack() {
    if (S.busy || !S.pending.length) return;
    var items = S.pending.filter(function (p) { return p.rows.length; });
    if (!items.length) { toast('还没勾选格子，请先勾选要替换的格子再导出', 'warn'); return; }
    var snap = items.map(function (p) { return { p: p, rows: p.rows.slice() }; });
    S.busy = true;
    busy(true, '正在打包 zip…');
    try {
      var payload = snap.map(function (x) {
        return {
          id: x.p.id, name: x.p.charName, image_b64: x.p.b64, face_b64: null,
          selection: { kinds: [], clothes: [], faces: [], names: x.rows }
        };
      });
      var path = await invoke('export_pack', { items: payload, size: Number(S.size) });
      log('素材包已导出：' + path, 'ok');
      log('手机版：在 eratw「设置 → 素材导入」中选此 zip，再重启游戏', 'ok');
      toast('导出完成：' + path, 'ok');
    } catch (e) {
      log('请查看日志并重试导出：' + e, 'err');
      toast('请查看日志并重试导出：' + e, 'err', '重试', doPack);
    } finally {
      S.busy = false;
      busy(false);
    }
  }

  // 新建「我的差分」：给一个角色或全部角色在空位补一套 別立ちN/別顔N 登记行，
  // 图片先沿用原版；之后在清单里切到这一套，勾格子导入自己的图即可。
  async function doCreateSeries(all) {
    if (S.busy) return;
    if (!S.root) { toast('先选择游戏目录', 'warn'); return; }
    if (!S.sel) { toast('先在左边选择一个角色', 'warn'); return; }
    var ids;
    if (all) {
      ids = S.chars.map(function (c) { return c.id; });
      if (!ids.length) { toast('角色列表是空的，请先刷新角色列表', 'warn'); return; }
    } else {
      ids = [S.sel.id];
    }
    S.busy = true;
    busy(true, '正在查看空位…');
    var planFull, planBasic;
    try {
      planFull = await invoke('plan_series', { root: S.root, charIds: ids, template: 'full' }) || [];
      planBasic = await invoke('plan_series', { root: S.root, charIds: ids, template: 'basic' }) || [];
    } catch (e) {
      log('读取差分方案失败：' + e, 'err');
      toast('读取差分方案失败：' + e, 'err');
      return;
    } finally {
      S.busy = false;
      busy(false);
    }
    // 模板选择：完整 = 照抄原版全部格子；基础 = 每種類只留锚点格，其余自己填充
    var fullRows = planFull.reduce(function (a, p) { return a + p.stand_rows + p.face_rows; }, 0);
    var basicRows = planBasic.reduce(function (a, p) { return a + p.stand_rows + p.face_rows; }, 0);
    var template = await choiceBox(all ? '给全部角色新建差分' : '新建我的立绘差分', [
      '完整模板：照抄原版全部格子（' + fullRows + ' 格），建好就和原版一样，之后逐格换成自己的图。',
      '基础模板：只登记最基本的锚点格（' + basicRows + ' 格），其余格子全部自己填充。'
    ], [
      { text: '完整模板（' + fullRows + ' 格）', value: 'full', primary: true },
      { text: '基础模板（' + basicRows + ' 格）', value: 'basic' },
      { text: '取消', value: null }
    ], {
      tone: 'primary',
      icon: ICON_PLUS,
      subtitle: all ? '为全部角色各新建一套' : ('#' + S.sel.id + ' ' + S.sel.name)
    });
    if (!template) return;
    var plan = template === 'basic' ? planBasic : planFull;
    var okItems = plan.filter(function (p) { return p.slot > 0; });
    var skipItems = plan.filter(function (p) { return p.slot <= 0; });
    if (!okItems.length) {
      toast('没有可以新建差分的角色：' + (skipItems[0] ? skipItems[0].note : '请稍后重试'), 'warn');
      return;
    }
    var slotSet = {};
    okItems.forEach(function (p) { slotSet[p.slot] = true; });
    var slots = Object.keys(slotSet).map(Number).sort(function (a, b) { return a - b; });
    var totalRows = 0;
    okItems.forEach(function (p) { totalRows += p.stand_rows + p.face_rows; });
    var basicTpl = template === 'basic';
    var lines = [];
    if (all) {
      lines.push('将为 ' + okItems.length + ' 个角色各新建一套差分' + (slots.length === 1 ? '，统一放在「' + seriesLabel(slots[0]) + '」' : '，位置按各角色自己的空位安排'));
      lines.push('模板：' + (basicTpl ? '基础模板（只登记锚点格，共 ' + totalRows + ' 个）' : '完整模板（照抄原版全部格子，共 ' + totalRows + ' 个）'));
      if (skipItems.length) lines.push('有 ' + skipItems.length + ' 个角色没有原版立绘可参考，会自动跳过');
      if (slots.length === 1) {
        lines.push('之后在清单里切到「' + seriesLabel(slots[0]) + '」，把图片填充到格子');
        lines.push('游戏里切换：打开角色「身体情报」→ 点「[98] 立绘包」，切到「可选立绘' + slots[0] + '」');
      } else {
        lines.push('之后在清单里切到对应的差分，把图片填充到格子');
        lines.push('游戏里切换：打开角色「身体情报」→ 点「[98] 立绘包」，切到对应的「可选立绘N」');
      }
    } else {
      var p = okItems[0];
      lines.push('角色：#' + p.id + ' ' + p.name);
      lines.push('位置：' + seriesLabel(p.slot) + '（游戏里显示为「可选立绘' + p.slot + '」）');
      lines.push('模板：' + (basicTpl ? '基础模板（只登记锚点格，共 ' + (p.stand_rows + p.face_rows) + ' 个）' : '完整模板（照抄原版全部格子，共 ' + (p.stand_rows + p.face_rows) + ' 个）'));
      lines.push('之后在清单里切到「' + seriesLabel(p.slot) + '」，把图片填充到格子');
      lines.push('游戏里切换：打开这个角色的「身体情报」→ 点「[98] 立绘包」，切到「可选立绘' + p.slot + '」');
    }
    var ok = await confirmBox(all ? '给全部角色新建差分' : '新建我的立绘差分', lines, all ? '开始新建' : '新建差分', {
      tone: 'primary',
      icon: ICON_PLUS,
      note: '修改前会自动备份，可以撤销'
    });
    if (!ok) return;
    if (S.busy) return;

    S.busy = true;
    busy(true, '正在新建差分并补登记格子…');
    try {
      var rep = await invoke('create_series', { root: S.root, charIds: okItems.map(function (p) { return p.id; }), template: template });
      var made = (rep.created || []).filter(function (r) { return r.ok; });
      var bad = (rep.created || []).filter(function (r) { return !r.ok; });
      made.slice(0, 12).forEach(function (r) { log('#' + r.id + ' ' + r.name + ' — ' + r.note, 'ok'); });
      if (made.length > 12) log('…… 还有 ' + (made.length - 12) + ' 个角色也已新建', 'ok');
      bad.forEach(function (r) { log('#' + r.id + ' ' + r.name + ' 没有新建：' + r.note, 'warn'); });
      (rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
      if (rep.committed && made.length) {
        log('已在 ' + seriesLabel(made[0].slot) + ' 为 ' + made.length + ' 个角色新建差分，共补登记 ' + rep.rows + ' 行；重启游戏后生效', 'ok');
        S.lastImport = rep;
        await reloadChars();
        if (S.sel) {
          var mine = made.filter(function (r) { return r.id === S.sel.id; })[0];
          await selectChar(S.sel);
          if (mine) {
            S.seriesSel = mine.slot;
            renderSlots();
          }
        }
        if (bad.length) {
          toast('已新建 ' + made.length + ' 套差分，' + bad.length + ' 个角色跳过，请查看日志', 'warn', '查看日志', function () {
            openLog(true);
          });
        } else {
          toast('已新建 ' + made.length + ' 套差分（' + (slots.length === 1 ? seriesLabel(slots[0]) : '各自的空位') + '），重启游戏后可在 [98] 立绘包 里切换', 'ok', '看新差分', function () {
            el.slot_list.scrollIntoView({ block: 'nearest' });
          });
        }
      } else {
        toast('没有新建任何差分，请查看日志', 'warn', '查看日志', function () {
          openLog(true);
        });
      }
    } catch (e) {
      log('请查看日志并重试新建差分：' + e, 'err');
      toast('请查看日志并重试新建差分：' + e, 'err', '重试', function () { doCreateSeries(all); });
    } finally {
      S.busy = false;
      busy(false);
      renderSlots();
      renderActions();
    }
  }

  // 差分备注：写进 plugins/img_index.db 的 pack_name，游戏里悬停「差分[N]」时显示。
  async function doEditRemark(slot) {
    if (S.busy) return;
    if (!S.root) { toast('先选择游戏目录', 'warn'); return; }
    if (!S.sel) { toast('先在左边选择一个角色', 'warn'); return; }
    if (!S.remarkSupported) { toast(S.remarkNote || '当前游戏版本不支持差分备注（需要 4.981 的 plugins/img_index.db）', 'warn'); return; }
    var cur = S.remarks[slot] || '';
    var val = await promptBox('设置差分备注', [
      '这个备注会显示在游戏里悬停「' + seriesLabel(slot) + '」时的提示中（例如「现在：红魔馆女仆装」）。'
    ], {
      value: cur,
      placeholder: '例如：红白巫女服 / 自绘差分',
      maxLength: 24,
      okText: '保存',
      tone: 'primary',
      icon: ICON_EDIT,
      subtitle: '#' + S.sel.id + ' ' + S.sel.name + ' · ' + seriesLabel(slot),
      note: '写入 plugins/img_index.db · 留空保存可清除备注 · 修改前自动备份，可以撤销'
    });
    if (val === null) return;
    val = String(val).trim();
    if (val === cur) return;
    if (S.busy) return;
    S.busy = true;
    busy(true, '正在保存差分备注…');
    try {
      var rep = await invoke('set_series_remark', { root: S.root, charId: S.sel.id, slot: slot, remark: val });
      if (!rep || rep.ok === false || !rep.committed) {
        var why = (rep && rep.notes && rep.notes[0]) || '请查看日志';
        log('保存差分备注未完成：' + why, 'err');
        toast('没有保存成功：' + why, 'err');
        return;
      }
      if (val) S.remarks[slot] = val; else delete S.remarks[slot];
      (rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
      log('已保存「' + seriesLabel(slot) + '」的备注' + (val ? '：' + val : '（已清除）') + '；重启游戏后生效', 'ok');
      toast(val ? ('已保存备注：' + val + '，重启游戏后生效') : ('已清除「' + seriesLabel(slot) + '」的备注，重启游戏后生效'), 'ok', '撤销', doUndo);
      renderSlots();
    } catch (e) {
      log('请查看日志并重试保存差分备注：' + e, 'err');
      toast('请查看日志并重试保存差分备注：' + e, 'err');
    } finally {
      S.busy = false;
      busy(false);
      renderActions();
    }
  }

  // 右键菜单：复制 / 删除整套差分。写前确认、写后自动备份，撤销走「撤销上次导入」。
  async function doCopySeries(fromSlot) {
    if (S.busy) return;
    if (!S.root) { toast('先选择游戏目录', 'warn'); return; }
    if (!S.sel) { toast('先在左边选择一个角色', 'warn'); return; }
    var ok = await confirmBox('复制差分', [
      '把「' + seriesLabel(fromSlot) + '」的整组格子复制成一套新差分，放到这个角色最高的空位。',
      '新差分沿用这套差分的图片和设置，之后可以单独修改。'
    ], '复制差分', {
      tone: 'primary',
      icon: ICON_COPY,
      subtitle: '#' + S.sel.id + ' ' + S.sel.name,
      note: '修改前会自动备份，可以撤销'
    });
    if (!ok || S.busy) return;
    S.busy = true;
    busy(true, '正在复制差分…');
    try {
      var rep = await invoke('copy_series', { root: S.root, charId: S.sel.id, fromSlot: fromSlot });
      if (!rep || rep.ok === false || !rep.committed) {
        var why = (rep && rep.created && rep.created[0] && rep.created[0].note) || (rep && rep.notes && rep.notes[0]) || '请查看日志';
        log('复制差分未完成：' + why, 'err');
        (rep && rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
        toast('没有复制成功：' + why, 'err');
        return;
      }
      var made = (rep.created || []).filter(function (r) { return r.ok; })[0];
      (rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
      var targetLabel = made && made.slot > 0 ? seriesLabel(made.slot) : '新差分';
      log('已把「' + seriesLabel(fromSlot) + '」复制为「' + targetLabel + '」，共 ' + rep.rows + ' 行；重启游戏后生效', 'ok');
      toast('已复制为「' + targetLabel + '」，重启游戏后生效', 'ok');
      S.result = [];
      renderResult();
      await reloadChars();
      if (S.sel) await selectChar(S.sel);
      if (made && made.slot > 0) { S.seriesSel = made.slot; renderSlots(); }
      await refreshScanInfo();
    } catch (e) {
      log('请查看日志并重试复制差分：' + e, 'err');
      toast('请查看日志并重试复制差分：' + e, 'err');
    } finally {
      S.busy = false;
      busy(false);
      renderActions();
    }
  }

  async function doDeleteSeries(slot) {
    if (S.busy) return;
    if (!S.root) { toast('先选择游戏目录', 'warn'); return; }
    if (!S.sel) { toast('先在左边选择一个角色', 'warn'); return; }
    var ok = await confirmBox('删除差分', [
      '删除「' + seriesLabel(slot) + '」的全部登记行，游戏里这套差分会消失。',
      '差分0 和其他差分不受影响。'
    ], '删除差分', {
      tone: 'danger',
      icon: ICON_TRASH,
      subtitle: '#' + S.sel.id + ' ' + S.sel.name,
      note: '修改前会自动备份，可以撤销'
    });
    if (!ok || S.busy) return;
    S.busy = true;
    busy(true, '正在删除差分…');
    try {
      var rep = await invoke('delete_series', { root: S.root, charId: S.sel.id, slot: slot });
      if (!rep || rep.ok === false || !rep.committed) {
        var why = (rep && rep.created && rep.created[0] && rep.created[0].note) || (rep && rep.notes && rep.notes[0]) || '请查看日志';
        log('删除差分未完成：' + why, 'err');
        (rep && rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
        toast('没有删除成功：' + why, 'err');
        return;
      }
      (rep.notes || []).forEach(function (n) { log('· ' + n, 'warn'); });
      log('已删除「' + seriesLabel(slot) + '」，共 ' + rep.rows + ' 行；重启游戏后生效', 'ok');
      toast('已删除「' + seriesLabel(slot) + '」，重启游戏后生效', 'ok', '撤销', doUndo);
      S.result = [];
      renderResult();
      await reloadChars();
      if (S.sel) await selectChar(S.sel);
      await refreshScanInfo();
    } catch (e) {
      log('请查看日志并重试删除差分：' + e, 'err');
      toast('请查看日志并重试删除差分：' + e, 'err');
    } finally {
      S.busy = false;
      busy(false);
      renderActions();
    }
  }

  // ---------------------------------------------------------------- 右键菜单

  var ctxEl = null;

  function closeCtxMenu() {
    if (ctxEl && ctxEl.parentNode) ctxEl.parentNode.removeChild(ctxEl);
    ctxEl = null;
  }

  function openCtxMenu(x, y, items) {
    closeCtxMenu();
    if (!items || !items.length) return;
    var m = document.createElement('div');
    m.className = 'ctx-menu';
    m.setAttribute('role', 'menu');
    items.forEach(function (it) {
      if (it.sep) {
        var d = document.createElement('div');
        d.className = 'ctx-sep';
        m.appendChild(d);
        return;
      }
      var b = document.createElement('button');
      b.type = 'button';
      b.className = 'ctx-item' + (it.danger ? ' is-danger' : '');
      b.setAttribute('role', 'menuitem');
      if (it.disabled) b.disabled = true;
      if (it.icon) {
        var ic = document.createElement('span');
        ic.className = 'ctx-ico';
        ic.innerHTML = it.icon;
        b.appendChild(ic);
      }
      var lb = document.createElement('span');
      lb.className = 'ctx-label';
      lb.textContent = it.label;
      b.appendChild(lb);
      if (it.hint) {
        var h = document.createElement('span');
        h.className = 'ctx-hint';
        h.textContent = it.hint;
        b.appendChild(h);
      }
      b.onclick = function () {
        closeCtxMenu();
        if (it.onClick) it.onClick();
      };
      m.appendChild(b);
    });
    m.style.visibility = 'hidden';
    document.body.appendChild(m);
    var r = m.getBoundingClientRect();
    var vw = window.innerWidth || 0;
    var vh = window.innerHeight || 0;
    var left = Math.max(8, Math.min(x, vw - r.width - 8));
    var top = Math.max(8, Math.min(y, vh - r.height - 8));
    m.style.left = left + 'px';
    m.style.top = top + 'px';
    m.style.visibility = '';
    ctxEl = m;
    var first = m.querySelector('.ctx-item:not(:disabled)');
    if (first) { try { first.focus({ preventScroll: true }); } catch (e) { first.focus(); } }
  }

  function insertIntoField(field, text) {
    if (!text) return;
    field.focus();
    if (typeof field.setRangeText === 'function' && typeof field.selectionStart === 'number') {
      field.setRangeText(text, field.selectionStart, field.selectionEnd, 'end');
    } else {
      field.value += text;
    }
    field.dispatchEvent(new Event('input', { bubbles: true }));
  }

  function setupContextMenu() {
    // 全应用禁用浏览器默认右键菜单；差分条 / 格子行 / 输入框换成自己的菜单。
    document.addEventListener('contextmenu', function (e) {
      e.preventDefault();
      if (ctxEl && ctxEl.contains(e.target)) { closeCtxMenu(); return; }
      if (!el.modal.hidden) { closeCtxMenu(); return; }
      var t = e.target;
      if (!t || !t.closest) { closeCtxMenu(); return; }
      var chip = t.closest('.series-chip');
      if (chip) {
        var n = Number(chip.dataset.series);
        if (n >= 1) {
          var menuItems = [{
            label: '设置备注…',
            hint: S.remarkSupported ? '游戏内悬停显示' : '仅 4.981 支持',
            icon: ICON_EDIT,
            disabled: !S.remarkSupported,
            onClick: function () { doEditRemark(n); }
          }];
          menuItems.push({ label: '复制差分', hint: '另存为新差分', icon: ICON_COPY, onClick: function () { doCopySeries(n); } });
          menuItems.push({ label: '删除差分', hint: '整套移除', icon: ICON_TRASH, danger: true, onClick: function () { doDeleteSeries(n); } });
          openCtxMenu(e.clientX, e.clientY, menuItems);
        } else if (n === 0) {
          openCtxMenu(e.clientX, e.clientY, [
            { label: '复制差分0为新差分', hint: '新建差分', icon: ICON_PLUS, onClick: function () { doCreateSeries(false); } }
          ]);
        } else {
          closeCtxMenu();
        }
        return;
      }
      var item = t.closest('.slot-item');
      if (item) {
        var name = item.dataset.name;
        var slot = null;
        for (var i = 0; i < S.slots.length; i++) {
          if (S.slots[i].name === name) { slot = S.slots[i]; break; }
        }
        if (!slot) { closeCtxMenu(); return; }
        if (S.delMode) {
          var noDel0 = noDeleteReason(slot);
          var selNow = S.delSel.indexOf(slot.name) >= 0;
          openCtxMenu(e.clientX, e.clientY, [{
            label: noDel0 ? '不能删除' : (selNow ? '取消选中' : '选中这一格'),
            hint: noDel0 || '',
            icon: noDel0 ? ICON_TRASH : ICON_CHECK,
            danger: !noDel0 && !selNow,
            disabled: !!noDel0,
            onClick: function () { if (!S.busy) toggleDelSel(slot.name, !selNow); }
          }]);
          return;
        }
        var eyeBtn = item.querySelector('.slot-prev-btn');
        var items = [
          { label: '预览这一格', icon: ICON_EYE, onClick: function () { if (eyeBtn) eyeBtn.click(); } }
        ];
        if (slot.patched) {
          items.push({
            label: '清除这一格', hint: '恢复原版图', icon: ICON_UNDO,
            onClick: function () { if (!S.busy) doEditSlots('clear', S.sel ? S.sel.id : 0, [slot.name]); }
          });
        }
        var noDel = noDeleteReason(slot);
        items.push({
          label: noDel ? '不能删除' : '删除这一格',
          hint: noDel || '',
          icon: ICON_TRASH,
          danger: !noDel,
          disabled: !!noDel,
          onClick: function () { if (!S.busy) doEditSlots('delete', S.sel ? S.sel.id : 0, [slot.name]); }
        });
        openCtxMenu(e.clientX, e.clientY, items);
        return;
      }
      var field = t.closest('input, textarea');
      if (field && !field.disabled && !field.readOnly && (field.tagName === 'TEXTAREA' || field.type === 'text' || field.type === 'search')) {
        openCtxMenu(e.clientX, e.clientY, [
          {
            label: '复制',
            onClick: function () {
              field.focus();
              var sel = field.value.slice(field.selectionStart || 0, field.selectionEnd || 0);
              if (!sel) { toast('先选中要复制的内容', 'warn'); return; }
              if (navigator.clipboard && navigator.clipboard.writeText) {
                navigator.clipboard.writeText(sel).catch(function () { try { document.execCommand('copy'); } catch (e) { /* ignore */ } });
              } else {
                try { document.execCommand('copy'); } catch (e) { /* ignore */ }
              }
            }
          },
          {
            label: '粘贴',
            onClick: function () {
              if (navigator.clipboard && navigator.clipboard.readText) {
                navigator.clipboard.readText().then(function (txt) { insertIntoField(field, txt); })
                  .catch(function () { field.focus(); try { document.execCommand('paste'); } catch (e) { /* ignore */ } });
              } else {
                field.focus();
                try { document.execCommand('paste'); } catch (e) { /* ignore */ }
              }
            }
          },
          {
            label: '全选',
            onClick: function () { field.focus(); if (field.select) field.select(); }
          }
        ]);
        return;
      }
      closeCtxMenu();
    });

    document.addEventListener('pointerdown', function (e) {
      if (ctxEl && !ctxEl.contains(e.target)) closeCtxMenu();
    }, true);
    window.addEventListener('scroll', function () { if (ctxEl) closeCtxMenu(); }, true);
    window.addEventListener('resize', function () { if (ctxEl) closeCtxMenu(); });
    window.addEventListener('blur', function () { if (ctxEl) closeCtxMenu(); });
  }

  async function reloadChars() {
    if (!S.root) return;
    var root = S.root;
    try {
      var list = await invoke('list_chars', { root: root }) || [];
      if (S.root !== root) return;
      S.chars = list;
    } catch (e) {
      if (S.root !== root) return;
      log('请重新连接游戏后刷新角色列表：' + e, 'warn');
    }
    renderChars();
    el.stat_chars.textContent = S.chars.length + ' 个角色';
  }

  // ---------------------------------------------------------------- 游戏目录

  function setRootState(kind, text) {
    el.root_state.className = 'chip ' + kind;
    el.root_state.textContent = text;
  }

  function normalizeRootInput(s) {
    var t = String(s || '').trim();
    if ((t.charAt(0) === '"' && t.charAt(t.length - 1) === '"') || (t.charAt(0) === "'" && t.charAt(t.length - 1) === "'")) {
      t = t.slice(1, -1).trim();
    }
    return t;
  }

  function clearGameState() {
    S.sel = null;
    S.slots = [];
    S.slotFilter = '';
    S.seriesSel = -1;
    S.onlyChosen = false;
    S.delMode = false;
    S.delSel = [];
    S.delDeletable = 0;
    S.remarks = {};
    S.remarkSupported = false;
    S.remarkNote = '';
    S.groupAll = null;
    S.groupOpen = {};
    S.slotErr = '';
    S.pending = [];
    S.active = -1;
    S.result = [];
    S.lastImport = null;
    thumbCache = {};
    slotSeq++;
    if (el.slot_search) { el.slot_search.value = ''; el.slot_search.hidden = true; }
  }

  function setRootCollapsed(on) {
    if (!el.root_card) return;
    el.root_card.classList.toggle('is-collapsed', !!on);
    if (el.root_toggle) el.root_toggle.setAttribute('aria-expanded', on ? 'false' : 'true');
  }

  function isNarrow() {
    return window.innerWidth <= 899;
  }

  function setView(v) {
    if (v !== 'left' && v !== 'slots' && v !== 'right') return;
    S.view = v;
    if (el.app_body) el.app_body.setAttribute('data-view', v);
    if (el.mtabs) {
      Array.prototype.forEach.call(el.mtabs.querySelectorAll('.mtab'), function (b) {
        b.classList.toggle('is-on', b.getAttribute('data-view') === v);
      });
    }
  }

  function renderRootHint(info) {
    if (!info) return;
    el.root_hint.textContent = '立绘表：' + (info.stand_csv || '?') + ' · 脸图表：' + (info.face_csv || '?')
      + (info.rows_patched_hint ? ' · 已接管 ' + info.rows_patched_hint + ' 个格子' : '');
    el.root_hint.title = el.root_hint.textContent;
    if (el.root_mini) {
      var parts = String(info.root || '').replace(/[\\/]+$/, '').split(/[\\/]/);
      el.root_mini.textContent = parts[parts.length - 1] || '';
      el.root_mini.title = info.root || '';
    }
  }

  async function refreshScanInfo() {
    if (!S.root) return;
    var root = S.root;
    try {
      var info = await invoke('scan_game', { root: root });
      if (S.root !== root) return;
      S.info = info;
      renderRootHint(info);
    } catch (e) { /* 刷新提示失败不影响主流程 */ }
  }

  async function openGame(root) {
    root = normalizeRootInput(root);
    if (!root) return false;
    var seq = ++openSeq;
    setRootState('busy', '正在读取');
    try {
      var info = await invoke('scan_game', { root: root });
      if (seq !== openSeq) return false;
      var newRoot = normalizeRootInput(info.root);
      var changed = S.root && S.root !== newRoot;
      if (changed && S.pending.length) {
        var okSwitch = await confirmBox('切换游戏目录', [
          '当前还有 ' + S.pending.length + ' 张待装图片。',
          '切换后会清空待装清单和已勾的格子，图片需要重新添加。',
          '原来的游戏目录不会做任何修改。'
        ], '仍然切换', {
          tone: 'warn',
          icon: ICON_WARN,
          note: '已装进游戏的图片不受影响'
        });
        if (!okSwitch) {
          if (seq !== openSeq) return false;
          el.root_path.value = S.root;
          setRootState('ok', '已连接，' + S.chars.length + ' 个角色');
          return false;
        }
        if (seq !== openSeq) return false;
      }
      if (changed) {
        var had = S.pending.length;
        clearGameState();
        log(had ? '游戏目录已切换，之前的待装清单已清空' : '已切换游戏目录', 'warn');
      }
      S.root = newRoot;
      S.info = info;
      el.root_path.value = info.root;
      el.stat_root.textContent = info.root;
      el.stat_root.title = info.root;
      try { localStorage.setItem('pp.root', info.root); } catch (e) { /* 存不了偏好不影响使用 */ }
      setRootState('ok', '已连接，' + info.chars + ' 个角色');
      renderRootHint(info);
      setRootCollapsed(true);
      await reloadChars();
      if (seq !== openSeq) return false;
      log('已连接：' + info.chars + ' 个角色（已识别 ' + (info.rows_patched_hint || 0) + ' 个格子）', 'ok');
      if (S.sel) {
        var s = S.chars.filter(function (c) { return c.id === S.sel.id; })[0];
        if (s) selectChar(s);
      }
      renderActions();
      return true;
    } catch (e) {
      if (seq !== openSeq) return false;
      log('请检查目录权限：' + e, 'err');
      toast('这不是游戏根目录，请选择同时包含 resources 和 ERB 的那一层', 'err');
      if (S.root) {
        // 已经连着游戏时输错路径：保留原来的连接状态，别把「已连接」改成坏的
        el.root_path.value = S.root;
        setRootState('ok', '已连接，' + S.chars.length + ' 个角色');
      } else {
        setRootState('bad', '请选择游戏根目录');
        setRootCollapsed(false);
      }
      renderActions();
      return false;
    }
  }

  async function detect() {
    setRootState('busy', '读取中');
    try {
      var list = await invoke('detect_games') || [];
      var valid = list.filter(function (c) { return c.valid; });
      el.cand_wrap.hidden = true;
      el.cand_list.textContent = '';
      if (!valid.length) {
        setRootState('bad', '未连接');
        log('没找到游戏目录，点「选择…」或粘贴路径手动选择', 'warn');
        toast('没找到游戏目录，点「选择…」手动指定', 'warn', '选择…', pickFolder);
        return;
      }
      if (valid.length === 1) {
        log('自动找到游戏目录：' + valid[0].path, 'ok');
        await openGame(valid[0].path);
        return;
      }
      el.cand_wrap.hidden = false;
      valid.forEach(function (c) {
        var li = document.createElement('li');
        var b = document.createElement('button');
        b.className = 'btn btn-ghost btn-sm mono cand-item';
        b.textContent = c.label || c.path;
        b.onclick = function () { el.cand_wrap.hidden = true; openGame(c.path); };
        li.appendChild(b);
        el.cand_list.appendChild(li);
      });
      setRootState('warn', '找到 ' + valid.length + ' 个');
      log('找到 ' + valid.length + ' 个候选目录，选一个使用', 'warn');
    } catch (e) {
      setRootState('bad', '未连接');
      log('请手动选择游戏目录：' + e, 'err');
    }
  }

  async function pickFolder() {
    try {
      var p = await invoke('pick_folder');
      if (p) await openGame(p);
    } catch (e) {
      log('请在路径框粘贴游戏目录：' + e, 'err');
      toast('选择窗口打不开，可以在路径框里粘贴游戏目录后按回车', 'err');
    }
  }

  // ---------------------------------------------------------------- 帮助

  function helpBody() {
    var sections = [
      {
        title: '三步上手',
        open: true,
        rows: [
          ['选择游戏版本', '两种蛇版都支持：4.981 使用 .csv 表，4.980 画蛇添足版使用 .xml 表。工具会自动识别，不用手动选择。'],
          ['1', '点「自动找游戏」。如果没找到，点「选择…」或粘贴游戏目录后按回车。请选择同时包含 resources 和 ERB 文件夹的目录。'],
          ['2', '在左边选一个角色 → 把图片拖到中间上方 → 在「选择要替换的格子」里勾选要替换的格子。'],
          ['3', '点「一键装进游戏」，然后重启游戏。Emuera 只会在启动时读取资源表。']
        ]
      },
      {
        title: '清单里的几个标记',
        rows: [
          ['有图 / 缺图', '表示游戏原本使用的图片还在不在。显示「缺图」通常是整合包漏了素材，勾选这个格子并导入图片就能补上。'],
          ['已改', '表示这一格已经换成导入的新图片。撤销后会恢复原来的图片。'],
          ['画布', '高清立绘的合成画布。预览为纯色，游戏不显示该画面。'],
          ['差分 N', '游戏里每个角色可以有多套立绘，按编号分槽位：「差分0」是游戏初始立绘，「差分1」起是整合包或你自己加的差分。点「＋ 新建我的差分」可以给自己加一套；在差分按钮上点右键，可以设置备注、复制或整套删除这一套差分。'],
          ['预览', '点「预览」可以查看这一格当前的图片。确认没选错，再勾选即可，不用打开游戏。']
        ]
      },
      {
        title: '做一套自己的立绘差分',
        rows: [
          ['新建差分', '选好角色，点清单上方的「＋ 新建我的差分」，选择模板：完整模板照抄原版全部格子；基础模板只登记最基本的锚点格。点「给全部角色新建」可以一次给所有角色各建一套，并尽量放在同一个编号上。'],
          ['填入自己的图', '建好以后，在清单上方切到新差分（如「差分10」），勾选要换的格子，再把图片填充进去。没改的格子继续显示原版，改过的才显示你的图。'],
          ['复制 / 删除差分', '在清单上方的差分按钮上点右键：选「复制差分」会把这一套整组格子另存为一套新差分；选「删除差分」会把整套差分删掉（差分0 不能删）。操作前都会备份，可以撤销。'],
          ['差分备注', '在差分按钮上点右键选「设置备注…」，或选中某个差分后点差分条上的「添加备注」。设置后，游戏里悬停「差分[N]」就会显示「现在：你的备注」（例如给自绘差分起个名字）。需要 4.981 版的 plugins/img_index.db；4.980 版不支持。'],
          ['在游戏里切换', '重启游戏后，打开角色的「身体情报」，点「[98] 立绘包」按钮，切到「可选立绘N」即可。切回「初始立绘」就是原版。'],
          ['会不会影响原版', '不会。新差分是单独一套登记，原版的行和图片都不动；撤销上次导入会把新差分整段撤掉。']
        ]
      },
      {
        title: '常见问题',
        rows: [
          ['为什么要重启游戏', '游戏只在启动时读取立绘清单。运行中修改不会马上显示，关闭游戏再打开就会更新。'],
          ['格子显示「缺图」', '表示这个格子原来使用的图片不在游戏目录里，通常是整合包缺了素材。勾选它，再导入自己的图片就能补上。'],
          ['拖拽填充', '把右侧待装图片的卡片拖到中间某个格子上，这一格就填充这张图。一格只能归一张图，被占用的格子会自动转给拖入的图。'],
          ['删除格子', '点格子行尾的删除图标（垃圾桶），确认后删除这一格；也可以右键格子选「删除这一格」。原版行、差分锚点行和合成画布不能删；删错可以撤销。'],
          ['批量删除', '点清单上方的「批量删除」进入删除模式，直接点格子或点「选中本组」勾选要删的项，底部点「删除选中（N）」统一确认；「全选可删」只选当前筛选里能删的格子。按 Esc 或点「取消」退出。'],
          ['导入后没有变化', '先看「装好了」对照卡里有没有这个格子，再检查是否已经重启游戏。'],
          ['装错了想改', '导入过的格子行尾有清除图标，点它恢复成游戏原来的图片；不要的格子点行尾删除图标（或右键选「删除这一格」）。都能撤销。'],
          ['手机上怎么添加图片', '手机版可以从任意位置选图，也可以在文件管理器里分享图片给本工具。找不到游戏目录时，使用「导出素材包」，再到游戏「设置 → 素材导入」中选择 zip 文件。'],
          ['想恢复原样怎么办', '点「撤销上次导入」即可恢复上一次修改。备份保存在 游戏目录\\_立绘邮差\\backup\\。'],
          ['会不会弄坏游戏', '工具只会修改你勾选的行，并把新图片写入 _导入/ 目录。修改前会备份整张表，之后可以一键撤销。']
        ]
      },
      {
        title: '快捷键',
        rows: [
          ['Ctrl+O', '选图：Ctrl+O · 撤销上次导入：Ctrl+Z · 一键装进游戏：Ctrl+Enter · 帮助：F1 · 日志：Ctrl+` · 搜索角色：/']
        ]
      }
    ];
    var wrap = document.createElement('div');
    sections.forEach(function (sec) {
      var det = document.createElement('details');
      det.className = 'help-sec';
      if (sec.open) det.open = true;
      var sum = document.createElement('summary');
      sum.textContent = sec.title;
      det.appendChild(sum);
      var body = document.createElement('div');
      body.className = 'help-sec-body';
      sec.rows.forEach(function (r) {
        var row = document.createElement('div');
        row.className = 'help-row';
        var k = document.createElement('b');
        k.textContent = r[0];
        var v = document.createElement('span');
        v.textContent = r[1];
        row.appendChild(k);
        row.appendChild(v);
        body.appendChild(row);
      });
      det.appendChild(body);
      wrap.appendChild(det);
    });
    return wrap;
  }

  function openHelp(on) {
    el.help.hidden = !on;
    if (on && !el.help_body.childNodes.length) el.help_body.appendChild(helpBody());
  }

  function openAbout(on) {
    if (!el.about) return;
    if (on) closeCtxMenu();
    el.about.hidden = !on;
  }

  // ---------------------------------------------------------------- 窗口

  // Tauri 2 是 window.__TAURI__.window.getCurrentWindow()；v1 才是 getCurrent()。
  // 这两个都兜一下，免得再被版本差异打断。
  function curWindow() {
    if (!(TAURI && TAURI.window)) return null;
    try {
      if (typeof TAURI.window.getCurrentWindow === 'function') return TAURI.window.getCurrentWindow();
      if (typeof TAURI.window.getCurrent === 'function') return TAURI.window.getCurrent();
    } catch (e) { /* 窗口还没就绪 */ }
    return null;
  }

  function winCall(name, arg) {
    var w = curWindow();
    if (!w) { toast('窗口按钮仅在打包后的桌面版中可用', 'warn'); return Promise.resolve(null); }
    if (typeof w[name] !== 'function') { log('当前版本不支持这个窗口操作：' + name, 'warn'); return Promise.resolve(null); }
    try {
      var r = arg === undefined ? w[name]() : w[name](arg);
      if (r && typeof r.then === 'function') {
        return r.catch(function (e) {
          log('请重试窗口操作（' + name + '）：' + e, 'warn');
          return null;
        });
      }
      return Promise.resolve(r);
    } catch (e) {
      log('请重试窗口操作（' + name + '）：' + e, 'warn');
      return Promise.resolve(null);
    }
  }

  function winToggleMax() {
    var w = curWindow();
    if (!w) return;
    if (typeof w.toggleMaximize === 'function') { winCall('toggleMaximize'); return; }
    winCall('isMaximized').then(function (m) {
      if (m === null || m === undefined) return;
      winCall(m ? 'unmaximize' : 'maximize');
    });
  }

  // ---------------------------------------------------------------- 事件

  function dropPathsToImages(paths) {
    if (!paths || !paths.length) return;
    invoke('read_files', { paths: paths }).then(function (list) {
      var imgs = (list || []).map(function (f) { return { name: f.name, b64: f.b64, err: f.err }; });
      if (imgs.length) addImages(imgs);
    }).catch(function (e) {
      toast('请重新选择文件：' + e, 'err');
    });
  }

  function setupNativeDrop() {
    if (!(TAURI && TAURI.webview) || typeof TAURI.webview.getCurrentWebview !== 'function') return;
    var wv = null;
    try { wv = TAURI.webview.getCurrentWebview(); } catch (e) { return; }
    if (!wv || typeof wv.onDragDropEvent !== 'function') return;
    try {
      var p = wv.onDragDropEvent(function (ev) {
        var d = ev && ev.payload ? ev.payload : ev;
        if (!d || !d.type) return;
        if (d.type === 'enter' || d.type === 'over') { el.drop.classList.add('is-over'); return; }
        if (d.type === 'leave') { el.drop.classList.remove('is-over'); return; }
        if (d.type === 'drop') {
          el.drop.classList.remove('is-over');
          dropPathsToImages(d.paths || []);
        }
      });
      if (p && typeof p.catch === 'function') p.catch(function () {});
    } catch (e) { /* 老版本没有这个事件，网页层 drop 仍在 */ }
  }

  function bind() {
    el.btn_detect.onclick = detect;
    el.btn_pick.onclick = pickFolder;
    el.btn_open.onclick = function () {
      if (!S.root) return;
      invoke('open_root', { root: S.root }).catch(function (e) { log(String(e), 'warn'); });
    };
    // 路径框也能手输 / 粘贴（安卓没有文件夹选择框时靠它）
    el.root_path.onkeydown = function (e) {
      if (e.key === 'Enter') {
        e.preventDefault();
        var v = normalizeRootInput(el.root_path.value);
        if (v && v !== S.root) openGame(v);
      }
    };
    el.root_path.onchange = function () {
      var v = normalizeRootInput(el.root_path.value);
      if (v && v !== S.root) openGame(v);
    };
    el.char_search.oninput = renderChars;
    el.char_search.onkeydown = function (e) {
      if (e.key === 'Escape' && el.char_search.value) {
        e.preventDefault();
        el.char_search.value = '';
        renderChars();
      }
    };
    el.slot_search.oninput = function () { S.slotFilter = el.slot_search.value; renderSlots(); };
    setupSlotDrag();
    setupContextMenu();
    if (el.btn_batch_del) {
      el.btn_batch_del.innerHTML = ICON_TRASH + '<span class="tool-label">批量删除</span>';
      el.btn_batch_del.onclick = function () {
        if (S.busy) return;
        if (!S.sel || !S.slots.length) { toast('先选择一个角色并读到立绘清单', 'warn'); return; }
        setDelMode(!S.delMode);
      };
    }
    if (el.del_all) el.del_all.onclick = delSelectAll;
    if (el.del_none) el.del_none.onclick = delClear;
    if (el.del_cancel) el.del_cancel.onclick = function () { setDelMode(false); };
    if (el.del_confirm) el.del_confirm.onclick = confirmDelSelected;
    el.slot_search.onkeydown = function (e) {
      if (e.key === 'Escape' && el.slot_search.value) {
        e.preventDefault();
        el.slot_search.value = '';
        S.slotFilter = '';
        renderSlots();
      }
    };
    el.slot_all.onclick = function () {
      if (S.busy) return;
      var item = activeItem();
      if (!item) { toast('先添加图片，再勾选格子', 'warn'); return; }
        var names = uniqueNames(filteredSlots(true));
      var moved = 0;
      names.forEach(function (n) { moved += claimRow(n, item); });
      if (moved) log('全选：有 ' + moved + ' 个格子改由这张图片接管，并从另一张待装图片中移除', 'warn');
      renderSlots(); renderPending(); renderActions();
    };
    el.slot_only_missing.onclick = function () {
      if (S.busy) return;
      var item = activeItem();
      if (!item) { toast('先添加图片，再勾选格子', 'warn'); return; }
        var names = uniqueNames(filteredSlots(true).filter(function (s) { return !s.exists; }));
      var moved = 0;
      names.forEach(function (n) { moved += claimRow(n, item); });
      if (moved) log('只选缺图：有 ' + moved + ' 个格子改由这张图片接管，并从另一张待装图片中移除', 'warn');
      if (!names.length) toast('这个角色没有缺图的格子', 'ok');
      renderSlots(); renderPending(); renderActions();
    };
    el.slot_clear.onclick = function () {
      if (S.busy) return;
      var item = activeItem();
      if (!item) return;
        item.rows = [];
      renderSlots(); renderPending(); renderActions();
    };
    el.result_undo.onclick = doUndo;
    el.result_close.onclick = function () {
      S.result = [];
      renderResult();
    };
    el.btn_import.onclick = doImport;
    el.btn_undo.onclick = doUndo;
    el.btn_pack.onclick = doPack;
    el.btn_clear.onclick = function () {
      if (S.busy || !S.pending.length) return;
      var snapPending = S.pending.slice();
      var snapActive = S.active;
      S.pending = []; S.active = -1;
      renderPending(); renderSlots(); renderActions(); renderChars();
      toast('清单已清空', 'ok', '撤销', function () {
        if (S.busy) return;
        // 清空后如果又加了新图片，把原来那批接回前面，不覆盖新加的
        S.pending = snapPending.concat(S.pending);
        S.active = snapActive >= 0 ? snapActive : (S.pending.length ? 0 : -1);
        renderPending(); renderSlots(); renderActions(); renderChars();
      });
    };
    el.btn_files.onclick = function () { el.file_input.click(); };
    el.file_input.onchange = function () {
      var files = Array.prototype.slice.call(el.file_input.files || []);
      el.file_input.value = '';
      if (!files.length) return;
      Promise.all(files.map(readAsB64)).then(addImages);
    };
    el.btn_help.onclick = function () { openHelp(true); };
    el.help_close.onclick = function () { openHelp(false); };
    el.help.addEventListener('click', function (e) { if (e.target === el.help) openHelp(false); });
    if (el.btn_about) el.btn_about.onclick = function () { openAbout(true); };
    if (el.about_close) el.about_close.onclick = function () { openAbout(false); };
    if (el.about_ok) el.about_ok.onclick = function () { openAbout(false); };
    if (el.about) el.about.addEventListener('click', function (e) { if (e.target === el.about) openAbout(false); });
    el.size_sel.onchange = function () {
      if (S.busy) { el.size_sel.value = String(S.size); return; }
      S.size = Number(el.size_sel.value);
      log('画布尺寸已调整为 ' + S.size + 'px');
      if (S.pending.length) resizePending();
    };
    el.log_copy.onclick = function () {
      var text = S.logs.map(function (l) {
        return l.at.toTimeString().slice(0, 8) + ' ' + l.text;
      }).join('\n');
      if (navigator.clipboard) {
        navigator.clipboard.writeText(text).then(function () { toast('日志已复制', 'ok'); })
          .catch(function () { toast('复制失败，请手动选中并复制日志', 'warn'); });
      } else {
        toast('当前环境不支持一键复制，请手动选中并复制日志', 'warn');
      }
    };
    el.log_toggle.onclick = function () { openLog(isLogCollapsed()); };
    if (el.log_hide) el.log_hide.onclick = function () { openLog(false); };
    if (el.btn_undo_top) el.btn_undo_top.onclick = doUndo;
    if (el.root_toggle) el.root_toggle.onclick = function () { setRootCollapsed(!el.root_card.classList.contains('is-collapsed')); };
    if (el.btn_only_chosen) el.btn_only_chosen.onclick = function () {
      if (S.busy || !activeItem()) return;
      S.onlyChosen = !S.onlyChosen;
      renderSlots();
    };
    if (el.btn_groups_all) el.btn_groups_all.onclick = function () {
      var ds = Array.prototype.slice.call(el.slot_list.querySelectorAll('details.slot-group'));
      if (!ds.length) return;
      var anyOpen = ds.some(function (d) { return d.open; });
      ds.forEach(function (d) { d.open = !anyOpen; });
      S.groupAll = !anyOpen;
      S.groupOpen = {};
      el.btn_groups_all.textContent = !anyOpen ? '全部折叠' : '全部展开';
    };
    if (el.mtabs) {
      Array.prototype.forEach.call(el.mtabs.querySelectorAll('.mtab'), function (b) {
        b.onclick = function () { setView(b.getAttribute('data-view')); };
      });
    }
    el.wc_min.onclick = function () { winCall('minimize'); };
    el.wc_max.onclick = function () { winToggleMax(); };
    el.wc_close.onclick = function () { winCall('close'); };

    // 标题栏拖拽 / 双击最大化：Tauri 2 的 core:window 指令要能力清单放行（capabilities/default.json）
    if (el.chrome) {
      el.chrome.addEventListener('mousedown', function (e) {
        if (e.button !== 0) return;
        if (e.target.closest('button, input, select, a, textarea')) return;
        if (S.platform === 'android') return;
        winCall('startDragging');
      });
      el.chrome.addEventListener('dblclick', function (e) {
        if (e.target.closest('button, input, select, a, textarea')) return;
        winToggleMax();
      });
    }

    // 拖放（含手机的"分享过来"）：整块区域也能点开选图
    ['dragenter', 'dragover'].forEach(function (ev) {
      el.drop.addEventListener(ev, function (e) { e.preventDefault(); el.drop.classList.add('is-over'); });
    });
    ['dragleave', 'drop'].forEach(function (ev) {
      el.drop.addEventListener(ev, function (e) { e.preventDefault(); el.drop.classList.remove('is-over'); });
    });
    el.drop.addEventListener('drop', function (e) {
      var files = e.dataTransfer && e.dataTransfer.files ? Array.prototype.slice.call(e.dataTransfer.files) : [];
      if (files.length) { Promise.all(files.map(readAsB64)).then(addImages); return; }
      toast('无法添加这个文件，试试点「选图」', 'warn');
    });
    el.drop.addEventListener('click', function (e) {
      if (e.target.closest('button, input')) return;
      el.file_input.click();
    });
    // Windows 桌面版开了 dragDropEnabled 时系统会接管文件拖放，网页层的 drop 事件收不到，
    // 必须监听 Tauri 的原生拖放事件，再把真实路径交给后端读文件（同一套 addImages 流程）。
    setupNativeDrop();

    document.addEventListener('keydown', function (e) {
      if (ctxEl) {
        if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeCtxMenu(); return; }
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          var list = Array.prototype.slice.call(ctxEl.querySelectorAll('.ctx-item:not(:disabled)'));
          if (list.length) {
            e.preventDefault();
            var at = list.indexOf(document.activeElement);
            var next = e.key === 'ArrowDown' ? (at + 1) % list.length : (at - 1 + list.length) % list.length;
            list[next].focus();
          }
          return;
        }
      }
      // 确认框打开时只让确认框自己的 Esc / Enter 生效，别让全局快捷键二次触发导入/撤销。
      if (!el.modal.hidden) return;
      if (el.about && !el.about.hidden) {
        if (e.key === 'Escape') { e.preventDefault(); openAbout(false); }
        return;
      }
      if (S.busy) return;
      var mod = e.ctrlKey || e.metaKey;
      if (e.key === 'F1') { e.preventDefault(); openHelp(el.help.hidden); return; }
      if (mod && e.key === '`') { e.preventDefault(); openLog(isLogCollapsed()); return; }
      if (e.key === 'Escape') {
        if (!el.help.hidden) { openHelp(false); return; }
        if (!isLogCollapsed()) { openLog(false); return; }
        if (S.delMode) { e.preventDefault(); setDelMode(false); return; }
        return;
      }
      var tag = (e.target && e.target.tagName) || '';
      var inField = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
      if (e.key === '/' && !inField) {
        e.preventDefault();
        el.char_search.focus();
        el.char_search.select();
        return;
      }
      if (mod && e.key.toLowerCase() === 'o') { e.preventDefault(); el.file_input.click(); return; }
      if (mod && e.key.toLowerCase() === 'z') {
        // 在输入框里按 Ctrl+Z 是撤销打字，不要误触发「撤销上次导入」。
        if (inField) return;
        e.preventDefault();
        doUndo();
        return;
      }
      if (mod && e.key === 'Enter') { e.preventDefault(); doImport(); return; }
    });
  }

  // ---------------------------------------------------------------- 启动

  async function boot() {
    bind();
    renderLog();
    renderActions();
    renderResult();
    updateLogBtn();
    setView('left');
    log('立绘邮差已启动：① 找游戏 ② 选角色 ③ 加图 ④ 勾格子 ⑤ 装进游戏', 'ok');
    try { S.platform = await invoke('which_platform'); } catch (e) { S.platform = 'desktop'; }
    el.stat_plat.textContent = S.platform === 'android' ? 'Android 端' : 'PC 端';
    if (S.platform === 'android') {
      el.drop.querySelector('.drop-sub').textContent = '点这里选图，也可以在文件管理器里多选图片后分享过来；图片尺寸不限';
      var wc = document.querySelector('.chrome-winctl');
      if (wc) wc.style.display = 'none';
      // 手机没有文件夹选择框 / 资源管理器，按钮留着只会点出一串报错
      if (el.btn_pick) el.btn_pick.hidden = true;
      if (el.btn_open) el.btn_open.hidden = true;
      el.root_path.placeholder = '自动找游戏，或粘贴游戏目录后按回车';
    }
    var saved = '';
    try { saved = localStorage.getItem('pp.root') || ''; } catch (e) { saved = ''; }
    var opened = false;
    if (saved) opened = await openGame(saved);
    if (!opened) {
      try { localStorage.removeItem('pp.root'); } catch (e) { /* ignore */ }
      await detect();
    }
    window.__ppDebug = { state: S, addImages: addImages, openGame: openGame, renderResult: renderResult, doCreateSeries: doCreateSeries, doEditSlots: doEditSlots, setView: setView, openLog: openLog, setRootCollapsed: setRootCollapsed, renderAll: function () { renderChars(); renderSlots(); renderPending(); renderActions(); renderResult(); } };
  }

  if (document.readyState === 'loading') window.addEventListener('DOMContentLoaded', boot);
  else boot();
})();
