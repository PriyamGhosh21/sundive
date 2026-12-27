(() => {
  'use strict';

  const send = (obj) => {
    try {
      window.ipc.postMessage(JSON.stringify(obj));
    } catch (_) {}
  };

  let snap = null;
  let activeTab = 'today';

  const tabBtns = Array.from(document.querySelectorAll('.seg-btn'));
  const panels = {
    today: document.getElementById('panel-today'),
    calendar: document.getElementById('panel-calendar'),
    achievements: document.getElementById('panel-achievements'),
    settings: document.getElementById('panel-settings'),
  };

  // Gauge path "M 22 118 A 88 88 0 1 1 198 118" is a semicircle centred on (110, 118)
  const GAUGE_RADIUS = 88;
  const GAUGE_ARC_LEN = Math.PI * GAUGE_RADIUS;

  function formatShort(secs) {
    const s = Math.max(0, Math.floor(secs || 0));
    const mins = Math.floor(s / 60);
    const h = Math.floor(mins / 60);
    const m = mins % 60;
    if (h > 0 && m > 0) return `${h}h ${String(m).padStart(2, '0')}m`;
    if (h > 0) return `${h}h`;
    return `${m}m`;
  }

  function formatMinuteOfDay(mins) {
    const h24 = Math.floor(mins / 60) % 24;
    const m = mins % 60;
    const suffix = h24 >= 12 ? 'PM' : 'AM';
    const h12 = h24 % 12 === 0 ? 12 : h24 % 12;
    return `${h12}:${String(m).padStart(2, '0')} ${suffix}`;
  }

  function switchTab(name) {
    if (!panels[name]) return;
    activeTab = name;
    tabBtns.forEach((b) => {
      const on = b.dataset.tab === name;
      b.classList.toggle('active', on);
      b.setAttribute('aria-selected', on ? 'true' : 'false');
    });
    Object.entries(panels).forEach(([k, el]) => {
      el.classList.toggle('active', k === name);
    });
  }

  tabBtns.forEach((b) => b.addEventListener('click', () => switchTab(b.dataset.tab)));
  document.getElementById('btn-top-settings').addEventListener('click', () => switchTab('settings'));

  // Keyboard shortcuts (Ctrl+, opens settings; 1-4 switches tabs when not typing)
  document.addEventListener('keydown', (e) => {
    const tag = (e.target && e.target.tagName) || '';
    const typing = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
    if ((e.ctrlKey || e.metaKey) && e.key === ',') {
      e.preventDefault();
      switchTab('settings');
      return;
    }
    if (!typing && !e.ctrlKey && !e.altKey && !e.metaKey) {
      if (e.key === '1') switchTab('today');
      if (e.key === '2') switchTab('calendar');
      if (e.key === '3') switchTab('achievements');
      if (e.key === '4') switchTab('settings');
    }
  });

  // Hero controls
  document.getElementById('dash-btn-break').addEventListener('click', () => {
    send({ type: 'start_focus', minutes: 5, task: 'Short break', is_break: true });
  });

  document.getElementById('dash-btn-start').addEventListener('click', () => {
    if (snap && snap.active_session) {
      send({ type: 'toggle_pause' });
    } else {
      send({ type: 'start_focus', minutes: 25, task: (snap && snap.settings.today_one_thing) || null, is_break: false });
    }
  });

  const oneThingInput = document.getElementById('one-thing-input');
  let oneThingFocused = false;
  oneThingInput.addEventListener('focus', () => { oneThingFocused = true; });
  oneThingInput.addEventListener('blur', () => {
    oneThingFocused = false;
    send({ type: 'set_one_thing', text: oneThingInput.value });
  });
  oneThingInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      oneThingInput.blur();
    }
  });

  // Timeline hover popover
  const tlBar = document.getElementById('timeline-bar');
  const tlEmpty = document.getElementById('timeline-empty');
  const tlPopover = document.getElementById('tl-popover');
  const tlPopTitle = document.getElementById('tl-pop-title');
  const tlPopMeta = document.getElementById('tl-pop-meta');

  function renderToday(data) {
    const t = data.today;
    document.getElementById('today-date').textContent = t.date_label;
    document.getElementById('shutdown-label').textContent = t.shutdown_label;

    const frac = t.goal_secs > 0 ? Math.max(0, Math.min(1, t.productive_secs / t.goal_secs)) : 0;
    document.getElementById('gauge-fill').setAttribute('stroke-dashoffset', String(GAUGE_ARC_LEN * (1 - frac)));
    const goalHours = Math.round(t.goal_secs / 3600);
    document.getElementById('gauge-max-tick').textContent = `${goalHours}h`;
    document.getElementById('gauge-val').textContent = formatShort(t.productive_secs);
    document.getElementById('gauge-sub').textContent = `of ${goalHours}h goal`;

    // Knob runs from 180° (left end) over the top to 360° (right end)
    const rad = Math.PI * (1 + frac);
    const kx = 110 + GAUGE_RADIUS * Math.cos(rad);
    const ky = 118 + GAUGE_RADIUS * Math.sin(rad);
    const knob = document.getElementById('gauge-knob');
    knob.setAttribute('cx', kx.toFixed(1));
    knob.setAttribute('cy', ky.toFixed(1));

    document.getElementById('hero-headline').textContent = t.remaining_goal_label;
    document.getElementById('hero-blocks').textContent = `${t.blocks_done} of ${t.blocks_target} focus blocks done`;
    if (!oneThingFocused) {
      oneThingInput.value = data.settings.today_one_thing || '';
    }

    const ctaIcon = document.getElementById('dash-cta-icon');
    const ctaLabel = document.getElementById('dash-cta-label');
    if (data.active_session) {
      ctaIcon.textContent = data.active_session.paused ? '▷' : '❚❚';
      ctaLabel.textContent = data.active_session.paused ? 'Resume' : 'Pause';
    } else {
      ctaIcon.textContent = '▷';
      ctaLabel.textContent = 'Start 25 min';
    }

    document.getElementById('m-tracked').textContent = formatShort(t.tracked_secs);
    document.getElementById('m-tracked-sub').textContent = data.current_activity || 'Local only';
    document.getElementById('m-flow').textContent = String(t.flow_score);
    document.getElementById('m-flow-sub').textContent = `In flow for ${t.in_flow_mins}m`;
    document.getElementById('m-switches').textContent = String(t.switches);
    document.getElementById('m-switches-sub').textContent = t.switches_delta_label;
    document.getElementById('m-longest').textContent = `${t.longest_stretch_mins}m`;
    document.getElementById('m-streak-sub').textContent = `${t.streak_days}-day streak`;

    // Timeline segments
    tlBar.innerHTML = '';
    if (!t.timeline || t.timeline.length === 0) {
      tlEmpty.classList.remove('hidden');
    } else {
      tlEmpty.classList.add('hidden');
      const totalSecs = t.timeline.reduce((acc, s) => acc + Math.max(1, s.end_ts - s.start_ts), 0);
      t.timeline.forEach((seg) => {
        const dur = Math.max(1, seg.end_ts - seg.start_ts);
        const div = document.createElement('div');
        div.className = `tl-seg seg-${seg.category}`;
        div.style.flexGrow = String(dur);
        div.style.flexBasis = `${(dur / totalSecs) * 100}%`;
        div.setAttribute('role', 'listitem');
        div.setAttribute('aria-label', `${seg.label}, ${seg.time_range}, ${seg.category_label}`);
        div.addEventListener('mouseenter', () => {
          const barRect = tlBar.getBoundingClientRect();
          const segRect = div.getBoundingClientRect();
          const cx = Math.max(70, Math.min(barRect.width - 70, segRect.left - barRect.left + segRect.width / 2));
          tlPopTitle.textContent = seg.label;
          tlPopMeta.textContent = `${seg.time_range} · ${seg.duration_label} · ${seg.category_label}`;
          tlPopover.style.left = `${cx}px`;
          tlPopover.classList.remove('hidden');
        });
        div.addEventListener('mouseleave', () => tlPopover.classList.add('hidden'));
        tlBar.appendChild(div);
      });
    }

    // Focus blocks list
    const fbList = document.getElementById('focus-blocks-list');
    fbList.innerHTML = '';
    if (!t.focus_blocks || t.focus_blocks.length === 0) {
      const li = document.createElement('li');
      li.className = 'empty-row';
      li.textContent = 'No completed focus blocks yet today.';
      fbList.appendChild(li);
    } else {
      t.focus_blocks.forEach((fb) => {
        const li = document.createElement('li');
        const left = document.createElement('div');
        const title = document.createElement('div');
        title.className = 'list-primary';
        title.textContent = fb.task;
        const sub = document.createElement('div');
        sub.className = 'list-sub';
        sub.textContent = fb.time_range;
        left.append(title, sub);
        const right = document.createElement('div');
        right.className = 'list-meta';
        right.textContent = `${fb.duration_label}${fb.completed ? ' ✓' : ''}`;
        li.append(left, right);
        fbList.appendChild(li);
      });
    }

    // Insights
    const insList = document.getElementById('insights-list');
    insList.innerHTML = '';
    (t.insights || []).forEach((ins) => {
      const li = document.createElement('li');
      const wrap = document.createElement('div');
      const title = document.createElement('div');
      title.className = 'list-primary';
      title.textContent = ins.title;
      const sub = document.createElement('div');
      sub.className = 'list-sub';
      sub.textContent = ins.detail;
      wrap.append(title, sub);
      li.appendChild(wrap);
      insList.appendChild(li);
    });

    // Top apps
    const appsList = document.getElementById('top-apps-list');
    appsList.innerHTML = '';
    if (!t.top_apps || t.top_apps.length === 0) {
      const li = document.createElement('li');
      li.className = 'empty-row';
      li.textContent = 'Apps and domains will appear here automatically.';
      appsList.appendChild(li);
    } else {
      t.top_apps.forEach((a) => {
        const li = document.createElement('li');
        const left = document.createElement('span');
        left.className = 'list-primary';
        left.textContent = a.name;
        const right = document.createElement('span');
        right.className = 'list-meta';
        right.textContent = `${formatShort(a.secs)} · ${a.category_label}`;
        li.append(left, right);
        appsList.appendChild(li);
      });
    }
  }

  function renderCalendar(data) {
    const grid = document.getElementById('week-grid');
    const dateSel = document.getElementById('plan-date');
    const prevDate = dateSel.value;
    grid.innerHTML = '';
    dateSel.innerHTML = '';

    (data.week || []).forEach((day) => {
      const opt = document.createElement('option');
      opt.value = day.date;
      opt.textContent = `${day.weekday_short} ${day.day_num}`;
      if (prevDate ? day.date === prevDate : day.is_today) opt.selected = true;
      dateSel.appendChild(opt);

      const col = document.createElement('div');
      col.className = `day-col${day.is_today ? ' is-today' : ''}`;

      const head = document.createElement('div');
      head.className = 'day-head';
      const num = document.createElement('span');
      num.className = 'day-num';
      num.textContent = `${day.weekday_short} ${day.day_num}`;
      const trk = document.createElement('span');
      trk.className = 'day-tracked';
      trk.textContent = day.tracked_secs > 0 ? formatShort(day.tracked_secs) : '—';
      head.append(num, trk);
      col.appendChild(head);

      const miniBar = document.createElement('div');
      miniBar.className = 'day-mini-bar';
      (day.segments || []).forEach((seg) => {
        const d = document.createElement('div');
        d.className = `seg-${seg.category}`;
        d.style.flexGrow = String(Math.max(1, seg.end_ts - seg.start_ts));
        miniBar.appendChild(d);
      });
      col.appendChild(miniBar);

      (day.planned || []).forEach((p) => {
        const chip = document.createElement('div');
        chip.className = 'plan-chip';
        const strong = document.createElement('strong');
        strong.textContent = p.title;
        const meta = document.createElement('span');
        meta.textContent = `${formatMinuteOfDay(p.start_minute)} · ${p.duration_minutes}m`;
        const del = document.createElement('button');
        del.type = 'button';
        del.className = 'plan-del';
        del.setAttribute('aria-label', `Remove planned block ${p.title}`);
        del.textContent = '×';
        del.addEventListener('click', () => send({ type: 'remove_plan', id: p.id }));
        chip.append(strong, meta, del);
        col.appendChild(chip);
      });

      const confirmBtn = document.createElement('button');
      confirmBtn.type = 'button';
      confirmBtn.className = `day-confirm-btn${day.confirmed ? ' confirmed' : ''}`;
      confirmBtn.textContent = day.confirmed ? 'Confirmed ✓' : 'Confirm day';
      confirmBtn.style.marginTop = 'auto';
      confirmBtn.addEventListener('click', () => send({ type: 'toggle_confirm_date', date: day.date }));
      col.appendChild(confirmBtn);

      grid.appendChild(col);
    });
  }

  document.getElementById('plan-form').addEventListener('submit', (e) => {
    e.preventDefault();
    const date = document.getElementById('plan-date').value;
    const timeVal = document.getElementById('plan-time').value || '09:00';
    const [hh, mm] = timeVal.split(':').map(Number);
    const start_minute = (hh || 0) * 60 + (mm || 0);
    const duration_minutes = Number(document.getElementById('plan-dur').value) || 60;
    const titleInput = document.getElementById('plan-title');
    const title = titleInput.value.trim();
    const category = document.getElementById('plan-cat').value;
    if (!title) return;
    send({ type: 'add_plan', date, start_minute, duration_minutes, title, category });
    titleInput.value = '';
  });

  function renderAchievements(data) {
    const achs = data.achievements || [];
    const unlockedCount = achs.filter((a) => a.unlocked).length;
    document.getElementById('ach-summary').textContent = `${unlockedCount} of ${achs.length} unlocked · ${data.today.streak_days}-day streak`;
    const grid = document.getElementById('ach-grid');
    grid.innerHTML = '';
    achs.forEach((a) => {
      const card = document.createElement('div');
      card.className = `ach-card${a.unlocked ? ' unlocked' : ''}`;
      const badge = document.createElement('div');
      badge.className = 'ach-badge';
      badge.setAttribute('aria-hidden', 'true');
      badge.textContent = a.unlocked ? '✦' : '○';
      const title = document.createElement('div');
      title.className = 'ach-title';
      title.textContent = a.title;
      const sub = document.createElement('div');
      sub.className = 'ach-sub';
      sub.textContent = a.unlocked ? `Unlocked · ${a.subtitle}` : `${a.progress_pct}% · ${a.subtitle}`;
      const track = document.createElement('div');
      track.className = 'ach-track';
      const fill = document.createElement('div');
      fill.className = 'ach-fill';
      fill.style.width = `${a.progress_pct}%`;
      track.appendChild(fill);
      card.append(badge, title, sub, track);
      grid.appendChild(card);
    });
  }

  // The three look sliders edit whichever style is in use.
  const LOOKS = {
    scale: (v) => `${Math.round(v * 100)}%`,
    width: (v) => `${Math.round(v)} px`,
    opacity: (v) => `${Math.round(v * 100)}%`,
  };
  let islandStyle = 'notch';
  let monitorList = '';

  function renderIsland(data) {
    const s = data.settings;
    islandStyle = s.island_mode === 'pill' ? 'pill' : 'notch';
    const noun = islandStyle === 'pill' ? 'Pill' : 'Dynamic Island';
    Object.entries(LOOKS).forEach(([name, format]) => {
      const input = document.getElementById(`look-${name}`);
      const value = s[`${islandStyle}_${name}`];
      document.getElementById(`look-${name}-label`).textContent = `${noun} ${name === 'scale' ? 'size' : name}`;
      // Leave a slider alone while it is being used.
      if (document.activeElement !== input) input.value = String(value);
      document.getElementById(`look-${name}-value`).textContent = format(Number(input.value));
    });

    const choices = [
      { id: 'primary', label: 'Main display' },
      { id: 'follow', label: 'Display under the pointer' },
      { id: 'all', label: 'All displays' },
      ...(data.monitors || []),
    ];
    if (s.display && !choices.some((c) => c.id === s.display)) {
      choices.push({ id: s.display, label: 'Disconnected display' });
    }
    const select = document.getElementById('set-display');
    const list = JSON.stringify(choices);
    if (list !== monitorList) {
      monitorList = list;
      select.replaceChildren(...choices.map((c) => new Option(c.label, c.id)));
    }
    select.value = s.display || 'primary';

    document.getElementById('sw-media').setAttribute('aria-checked', String(!!s.show_media));
    document.getElementById('sw-agents').setAttribute('aria-checked', String(!!s.show_agents));
    document.getElementById('sw-builds').setAttribute('aria-checked', String(!!s.detect_builds));
    document.getElementById('sw-battery').setAttribute('aria-checked', String(!!s.battery_hud));
    document.getElementById('sw-full').setAttribute('aria-checked', String(!!s.full_charge_card));
    document.getElementById('sw-caps').setAttribute('aria-checked', String(!!s.caps_lock_hud));
    document.getElementById('sw-notices').setAttribute('aria-checked', String(!!s.notification_cards));
    document.getElementById('sw-usage').setAttribute('aria-checked', String(!!s.usage_alerts));
    document.getElementById('sw-glass').setAttribute('aria-checked', String(!!s.liquid_glass));
    document.getElementById('set-home-card').value = s.home_card || 'timer';
    document.getElementById('set-bar-art').value = s.bar_art || '';
    document.getElementById('sw-peek').setAttribute('aria-checked', String(!!s.hover_peek));
    document.getElementById('sw-autohide').setAttribute('aria-checked', String(!!s.auto_hide));
    document.getElementById('sw-blackbar').setAttribute('aria-checked', String(!!s.black_bar));
    const preset = document.getElementById('set-ai-preset');
    const ai = s.ai_command || '';
    preset.value = [...preset.options].some((o) => o.value === ai) ? ai : 'custom';
    const aiInput = document.getElementById('set-ai-command');
    if (document.activeElement !== aiInput) aiInput.value = ai;
    const pilotUrl = s.pilot_url || '';
    const pilotPreset = document.getElementById('set-pilot-preset');
    pilotPreset.value = [...pilotPreset.options].some((o) => o.value === pilotUrl) ? pilotUrl : 'custom';
    [['set-pilot-url', pilotUrl], ['set-pilot-model', s.pilot_model || '']].forEach(([id, value]) => {
      const input = document.getElementById(id);
      if (document.activeElement !== input) input.value = value;
    });
    const logins = {
      'cli:claude': 'Runs Claude Code, signed in as you (winget install Anthropic.ClaudeCode, then claude auth login). Uses your plan’s limits. Sundive never sees the login. Leave Model empty for its default',
      'cli:agy': 'Runs the Antigravity CLI, signed in as you (winget install Google.AntigravityCLI, then agy login). Google may review what it is sent, screenshots included, unless you opt out in Antigravity’s settings. “agy models” lists the models; leave Model empty for its default',
    };
    const notes = {
      'http://localhost:11434/v1': 'Runs on this PC, so nothing leaves it. Leave Model empty to use the first installed model that can see pictures. Small models are slow and often misread the screen',
      'http://localhost:1234/v1': 'Runs on this PC, so nothing leaves it. Leave Model empty to use the server’s first model, which must be one that can see pictures',
      'https://integrate.api.nvidia.com/v1': 'NVIDIA’s hosted models. Screenshots go to NVIDIA. Create a key at build.nvidia.com and save it below. Another model that sees pictures: qwen/qwen4-35b-a3b. For a NIM container on this PC, change Address to http://localhost:8000/v1 and empty Model',
    };
    const login = logins[pilotUrl];
    const note = login || notes[pilotUrl];
    document.getElementById('pilot-login-note').hidden = !note;
    document.getElementById('pilot-login-text').textContent = note || '';
    document.getElementById('pilot-url-row').hidden = !!login;
    document.getElementById('pilot-key-row').hidden = !!login;
    document.getElementById('set-pilot-key').disabled = !pilotUrl;
    document.getElementById('btn-pilot-key').disabled = !pilotUrl;
    document.getElementById('btn-pilot-forget').hidden = !data.pilot_key;
    document.getElementById('pilot-key-state').textContent = data.pilot_key
      ? 'A key is saved in Windows Credential Manager for this address'
      : 'Kept in Windows Credential Manager. Models on this PC need none';
    const exe = data.exe_path || 'sundive.exe';
    document.getElementById('cmd-connect-claude').textContent = `& "${exe}" connect claude`;
    document.getElementById('cmd-connect-codex').textContent = `& "${exe}" connect codex`;
    document.getElementById('cmd-mcp').textContent = `claude mcp add sundive -- "${exe}" mcp`;
  }

  Object.entries(LOOKS).forEach(([name, format]) => {
    const input = document.getElementById(`look-${name}`);
    input.addEventListener('input', () => {
      document.getElementById(`look-${name}-value`).textContent = format(Number(input.value));
      send({ type: 'update_setting', key: `${islandStyle}_${name}`, value: Number(input.value) });
    });
  });
  document.getElementById('set-voice').addEventListener('change', (e) => {
    send({ type: 'update_setting', key: 'voice', value: e.target.value });
    send({ type: 'try_voice' });
  });
  document.getElementById('btn-try-voice').addEventListener('click', () => send({ type: 'try_voice' }));
  document.getElementById('set-home-card').addEventListener('change', (e) => {
    send({ type: 'update_setting', key: 'home_card', value: e.target.value });
  });
  document.getElementById('set-bar-art').addEventListener('change', (e) => {
    send({ type: 'update_setting', key: 'bar_art', value: e.target.value });
  });
  document.getElementById('set-display').addEventListener('change', (e) => {
    send({ type: 'update_setting', key: 'display', value: e.target.value });
  });

  let voiceList = '';
  function renderVoices(data) {
    const voices = data.voices || [];
    const select = document.getElementById('set-voice');
    const list = JSON.stringify(voices);
    if (list !== voiceList) {
      voiceList = list;
      select.replaceChildren(...voices.map((v) => new Option(v.label, v.id)));
    }
    // With nothing picked, the first is what will be heard.
    const picked = voices.some((v) => v.id === data.settings.voice) ? data.settings.voice : voices[0]?.id;
    select.value = picked || '';
  }

  function renderSettings(data) {
    const s = data.settings;
    renderIsland(data);
    document.getElementById('set-goal').value = String(s.daily_goal_minutes);
    document.getElementById('set-shutdown').value = String(s.shutdown_hour);
    document.getElementById('set-nudge-secs').value = String(s.nudge_threshold_secs);
    document.getElementById('data-dir-label').textContent = data.data_dir;

    document.querySelectorAll('.mini-seg-btn').forEach((b) => {
      b.classList.toggle('active', b.dataset.mode === s.island_mode);
    });
    document.getElementById('sw-nudge').setAttribute('aria-checked', String(!!s.nudge_enabled));
    document.getElementById('sw-fullscreen').setAttribute('aria-checked', String(!!s.auto_hide_fullscreen));
    document.getElementById('sw-startup').setAttribute('aria-checked', String(!!s.launch_at_startup));
    document.getElementById('sw-clipboard').setAttribute('aria-checked', String(!!s.clipboard_history));
    document.getElementById('sw-voice').setAttribute('aria-checked', String(!!s.voice_replies));
    document.getElementById('sw-todo-ai').setAttribute('aria-checked', String(!!s.todo_ai));
    document.getElementById('sw-answers').setAttribute('aria-checked', String(!!s.meeting_answers));
    document.getElementById('sw-hidden').setAttribute('aria-checked', String(!!s.hide_from_capture));
    renderVoices(data);
    [['set-city', s.weather_city], ['set-calendar', s.calendar_url]].forEach(([id, value]) => {
      const input = document.getElementById(id);
      // Leave a field alone while it is being typed in.
      if (document.activeElement !== input) input.value = value || '';
    });

    // Rules list
    const rc = document.getElementById('rules-container');
    rc.innerHTML = '';
    (s.rules || []).forEach((r) => {
      const row = document.createElement('div');
      row.className = 'setting-row';
      const left = document.createElement('div');
      const pat = document.createElement('div');
      pat.className = 'rule-row-pattern';
      pat.textContent = r.pattern;
      const meta = document.createElement('div');
      meta.className = 's-desc';
      meta.textContent = r.category ? r.category.replace('_', ' ') : 'Default category';
      left.append(pat, meta);

      const right = document.createElement('div');
      right.className = 'row-btns';
      const sel = document.createElement('select');
      sel.className = 's-select';
      sel.setAttribute('aria-label', `Action for ${r.pattern}`);
      ['allow', 'remind', 'block'].forEach((act) => {
        const o = document.createElement('option');
        o.value = act;
        o.textContent = act[0].toUpperCase() + act.slice(1);
        if (r.action === act) o.selected = true;
        sel.appendChild(o);
      });
      sel.addEventListener('change', () => {
        send({ type: 'upsert_rule', pattern: r.pattern, action: sel.value, category: r.category || null });
      });
      const del = document.createElement('button');
      del.type = 'button';
      del.className = 'btn-secondary';
      del.textContent = 'Remove';
      del.addEventListener('click', () => send({ type: 'remove_rule', pattern: r.pattern }));
      right.append(sel, del);
      row.append(left, right);
      rc.appendChild(row);
    });
  }

  // Settings bindings
  document.getElementById('set-goal').addEventListener('change', (e) => {
    send({ type: 'update_setting', key: 'daily_goal_minutes', value: Number(e.target.value) });
  });
  document.getElementById('set-shutdown').addEventListener('change', (e) => {
    send({ type: 'update_setting', key: 'shutdown_hour', value: Number(e.target.value) });
  });
  document.getElementById('set-nudge-secs').addEventListener('change', (e) => {
    send({ type: 'update_setting', key: 'nudge_threshold_secs', value: Number(e.target.value) });
  });
  document.querySelectorAll('.mini-seg-btn').forEach((b) => {
    b.addEventListener('click', () => send({ type: 'set_island_mode', mode: b.dataset.mode }));
  });
  [
    ['sw-nudge', 'nudge_enabled'],
    ['sw-media', 'show_media'],
    ['sw-agents', 'show_agents'],
    ['sw-builds', 'detect_builds'],
    ['sw-battery', 'battery_hud'],
    ['sw-full', 'full_charge_card'],
    ['sw-caps', 'caps_lock_hud'],
    ['sw-notices', 'notification_cards'],
    ['sw-usage', 'usage_alerts'],
    ['sw-glass', 'liquid_glass'],
    ['sw-peek', 'hover_peek'],
    ['sw-autohide', 'auto_hide'],
    ['sw-blackbar', 'black_bar'],
    ['sw-fullscreen', 'auto_hide_fullscreen'],
    ['sw-startup', 'launch_at_startup'],
    ['sw-clipboard', 'clipboard_history'],
    ['sw-voice', 'voice_replies'],
    ['sw-todo-ai', 'todo_ai'],
    ['sw-answers', 'meeting_answers'],
    ['sw-hidden', 'hide_from_capture'],
  ].forEach(([id, key]) => {
    const el = document.getElementById(id);
    el.addEventListener('click', () => {
      const next = el.getAttribute('aria-checked') !== 'true';
      send({ type: 'update_setting', key, value: next });
    });
  });

  document.getElementById('set-ai-preset').addEventListener('change', (e) => {
    send({ type: 'update_setting', key: 'ai_command', value: e.target.value });
  });
  document.getElementById('set-pilot-preset').addEventListener('change', (e) => {
    const url = e.target.value;
    const model = url.includes('anthropic.com') ? 'claude-sonnet-5-6' : url.includes('api.nvidia.com') ? 'nvidia/nemotron-3.5-super-vl-120b-a12b' : '';
    send({ type: 'update_setting', key: 'pilot_url', value: url });
    send({ type: 'update_setting', key: 'pilot_model', value: model });
  });
  const pilotKey = document.getElementById('set-pilot-key');
  document.getElementById('btn-pilot-key').addEventListener('click', () => {
    if (!pilotKey.value.trim()) return;
    send({ type: 'set_pilot_key', key: pilotKey.value.trim() });
    pilotKey.value = '';
  });
  document.getElementById('btn-pilot-forget').addEventListener('click', () => send({ type: 'set_pilot_key', key: '' }));
  [['set-city', 'weather_city'], ['set-calendar', 'calendar_url'], ['set-ai-command', 'ai_command'], ['set-pilot-url', 'pilot_url'], ['set-pilot-model', 'pilot_model']].forEach(([id, key]) => {
    document.getElementById(id).addEventListener('change', (e) => {
      send({ type: 'update_setting', key, value: e.target.value.trim() });
    });
  });
  document.getElementById('btn-reset-position').addEventListener('click', () => send({ type: 'reset_position' }));

  document.getElementById('rule-form').addEventListener('submit', (e) => {
    e.preventDefault();
    const p = document.getElementById('rule-pattern');
    const pattern = p.value.trim();
    if (!pattern) return;
    send({
      type: 'upsert_rule',
      pattern,
      action: document.getElementById('rule-action').value,
      category: document.getElementById('rule-cat').value,
    });
    p.value = '';
  });

  document.getElementById('btn-open-focus-settings').addEventListener('click', () => send({ type: 'open_focus_settings' }));
  document.getElementById('btn-open-folder').addEventListener('click', () => send({ type: 'open_data_folder' }));
  document.getElementById('btn-export-csv').addEventListener('click', () => send({ type: 'export_csv' }));

  const btnClear = document.getElementById('btn-clear-data');
  const btnClearCancel = document.getElementById('btn-clear-cancel');
  const btnClearConfirm = document.getElementById('btn-clear-confirm');
  btnClear.addEventListener('click', () => {
    btnClear.classList.add('hidden');
    btnClearCancel.classList.remove('hidden');
    btnClearConfirm.classList.remove('hidden');
  });
  btnClearCancel.addEventListener('click', () => {
    btnClear.classList.remove('hidden');
    btnClearCancel.classList.add('hidden');
    btnClearConfirm.classList.add('hidden');
  });
  btnClearConfirm.addEventListener('click', () => {
    send({ type: 'clear_all_data' });
    btnClear.classList.remove('hidden');
    btnClearCancel.classList.add('hidden');
    btnClearConfirm.classList.add('hidden');
  });

  const toastEl = document.getElementById('toast');

  function render(data) {
    snap = data;
    const root = document.documentElement;
    root.classList.toggle('reduce-motion', !!data.a11y.reduce_motion);
    root.classList.toggle('reduce-transparency', !!data.a11y.reduce_transparency);
    root.classList.toggle('high-contrast', !!data.a11y.high_contrast);

    renderToday(data);
    renderCalendar(data);
    renderAchievements(data);
    renderSettings(data);

    if (data.toast) {
      toastEl.textContent = data.toast;
      toastEl.classList.remove('hidden');
    } else {
      toastEl.classList.add('hidden');
    }
  }

  window.__DAYGLASS_UPDATE__ = render;
  window.__DAYGLASS_TAB__ = switchTab;
  send({ type: 'ready' });
})();
