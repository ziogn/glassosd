// SPDX-FileCopyrightText: 2026 glassosd contributors
// SPDX-License-Identifier: GPL-2.0-or-later

'use strict';

(() => {
  // Key order matches glassosdrc lines 10-28 so the generated block can be
  // pasted into that file unchanged.
  const KEY_ORDER = [
    'Enabled',
    'Limit',
    'HistoryLength',
    'Timeout',
    'TimeoutLow',
    'TimeoutCritical',
    'HoverPause',
    'IndicateHidden',
    'CoalesceThreshold',
    'CoalesceWindowMs',
    'AutoCollapseOver',
    'IdleThresholdMs',
    'NewestFirst',
    'SnoozeMinutes',
    'QuietWhileBusy',
    'JobProgress',
    'AppProgress',
    'LockscreenPrivacy',
    'Portal'
  ];

  const categoryButtons = Array.from(document.querySelectorAll('.category-button'));
  const panels = Array.from(document.querySelectorAll('.panel'));
  const preview = document.getElementById('config-preview');
  const copyButton = document.getElementById('copy-config');
  const copyStatus = document.getElementById('copy-status');
  const controls = {};

  for (const key of KEY_ORDER) {
    const control = document.getElementById('key-' + key);
    if (!control) {
      throw new Error('missing control for ' + key);
    }
    controls[key] = control;
  }

  function selectCategory(category) {
    for (const button of categoryButtons) {
      const active = button.dataset.category === category;
      button.classList.toggle('active', active);
      button.setAttribute('aria-selected', active ? 'true' : 'false');
    }
    for (const panel of panels) {
      panel.hidden = panel.dataset.panel !== category;
    }
  }

  function valueOf(control) {
    if (control.dataset.kind === 'bool') {
      return control.checked ? 'true' : 'false';
    }
    return String(control.value).trim();
  }

  function renderConfig() {
    const lines = ['[Notifications]'];
    for (const key of KEY_ORDER) {
      lines.push(key + '=' + valueOf(controls[key]));
    }
    preview.textContent = lines.join('\n');
  }

  function fallbackCopy(text) {
    const area = document.createElement('textarea');
    area.value = text;
    area.setAttribute('readonly', '');
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.appendChild(area);
    area.select();
    const copied = document.execCommand('copy');
    area.remove();
    return copied;
  }

  function reportCopy(ok) {
    copyStatus.textContent = ok
      ? '已复制到剪贴板'
      : '复制失败，请手动选择配置文本复制';
  }

  for (const button of categoryButtons) {
    button.addEventListener('click', () => selectCategory(button.dataset.category));
  }

  for (const key of KEY_ORDER) {
    const control = controls[key];
    control.addEventListener('input', renderConfig);
    control.addEventListener('change', renderConfig);
  }

  copyButton.addEventListener('click', () => {
    const text = preview.textContent;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(
        () => reportCopy(true),
        () => reportCopy(fallbackCopy(text))
      );
    } else {
      reportCopy(fallbackCopy(text));
    }
  });

  selectCategory('basic');
  renderConfig();
})();
