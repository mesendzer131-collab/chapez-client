(() => {
  'use strict';

  const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  /* ---------- Навигация ---------- */
  const nav = $('#nav');
  const burger = $('#burger');
  const onScroll = () => nav.classList.toggle('is-scrolled', window.scrollY > 24);
  onScroll();
  window.addEventListener('scroll', onScroll, { passive: true });

  burger.addEventListener('click', () => {
    const open = nav.classList.toggle('is-open');
    burger.setAttribute('aria-expanded', String(open));
  });
  $$('#navLinks a').forEach((a) => a.addEventListener('click', () => {
    nav.classList.remove('is-open');
    burger.setAttribute('aria-expanded', 'false');
  }));

  /* ---------- Звёзды ---------- */
  const starsCanvas = $('#stars');
  const starCtx = starsCanvas.getContext('2d');
  let stars = [];
  let starW = 0, starH = 0, starDpr = 1;

  function buildStars() {
    starDpr = Math.min(window.devicePixelRatio || 1, 2);
    starW = window.innerWidth;
    starH = window.innerHeight;
    starsCanvas.width = Math.floor(starW * starDpr);
    starsCanvas.height = Math.floor(starH * starDpr);
    starCtx.setTransform(starDpr, 0, 0, starDpr, 0, 0);
    const count = Math.min(190, Math.max(70, Math.floor((starW * starH) / 9000)));
    stars = Array.from({ length: count }, () => ({
      x: Math.random() * starW,
      y: Math.random() * starH * 0.82,
      r: Math.random() * 1.35 + 0.35,
      a: Math.random() * 0.65 + 0.2,
      speed: Math.random() * 1.6 + 0.5,
      phase: Math.random() * Math.PI * 2,
      tint: Math.random() < 0.16 ? '180, 242, 114' : Math.random() < 0.3 ? '127, 227, 255' : '236, 245, 255',
    }));
  }

  function drawStars(t) {
    starCtx.clearRect(0, 0, starW, starH);
    for (const s of stars) {
      const alpha = s.a * (0.62 + 0.38 * Math.sin(t * 0.001 * s.speed + s.phase));
      starCtx.beginPath();
      starCtx.fillStyle = `rgba(${s.tint}, ${alpha.toFixed(3)})`;
      starCtx.arc(s.x, s.y, s.r, 0, Math.PI * 2);
      starCtx.fill();
      if (s.r > 1.25) {
        starCtx.globalAlpha = alpha * 0.4;
        starCtx.fillRect(s.x - s.r * 3.4, s.y - 0.4, s.r * 6.8, 0.8);
        starCtx.fillRect(s.x - 0.4, s.y - s.r * 3.4, 0.8, s.r * 6.8);
        starCtx.globalAlpha = 1;
      }
    }
  }

  /* ---------- Снег ---------- */
  const snowCanvas = $('#snow');
  const snowCtx = snowCanvas.getContext('2d');
  let flakes = [];
  let snowW = 0, snowH = 0, snowDpr = 1;

  function buildSnow() {
    snowDpr = Math.min(window.devicePixelRatio || 1, 2);
    snowW = window.innerWidth;
    snowH = window.innerHeight;
    snowCanvas.width = Math.floor(snowW * snowDpr);
    snowCanvas.height = Math.floor(snowH * snowDpr);
    snowCtx.setTransform(snowDpr, 0, 0, snowDpr, 0, 0);
    const count = Math.min(150, Math.max(45, Math.floor((snowW * snowH) / 14000)));
    flakes = Array.from({ length: count }, () => spawnFlake(true));
  }

  function spawnFlake(anywhere) {
    const layer = Math.random();
    const radius = layer < 0.55 ? 0.9 + Math.random() * 1.0 : layer < 0.9 ? 1.8 + Math.random() * 1.1 : 2.7 + Math.random() * 1.4;
    return {
      x: Math.random() * snowW,
      y: anywhere ? Math.random() * snowH : -12,
      r: radius,
      speed: 0.28 + radius * 0.26 + Math.random() * 0.35,
      drift: (Math.random() - 0.5) * 0.42,
      phase: Math.random() * Math.PI * 2,
      sway: 0.35 + Math.random() * 0.85,
      alpha: 0.35 + Math.random() * 0.5,
    };
  }

  function drawSnow(dt, t) {
    snowCtx.clearRect(0, 0, snowW, snowH);
    for (const f of flakes) {
      f.y += f.speed * dt;
      f.x += (f.drift + Math.sin(t * 0.0009 + f.phase) * f.sway) * dt;
      if (f.y > snowH + 14) Object.assign(f, spawnFlake(false));
      if (f.x < -16) f.x = snowW + 12;
      if (f.x > snowW + 16) f.x = -12;
      snowCtx.beginPath();
      snowCtx.fillStyle = `rgba(236, 246, 255, ${f.alpha.toFixed(3)})`;
      snowCtx.arc(f.x, f.y, f.r, 0, Math.PI * 2);
      snowCtx.fill();
      if (f.r > 2.4) {
        snowCtx.fillStyle = `rgba(180, 242, 114, ${(f.alpha * 0.32).toFixed(3)})`;
        snowCtx.beginPath();
        snowCtx.arc(f.x, f.y, f.r * 2.1, 0, Math.PI * 2);
        snowCtx.fill();
      }
    }
  }

  function resizeCanvases() {
    buildStars();
    buildSnow();
  }
  resizeCanvases();
  let resizeTimer = 0;
  window.addEventListener('resize', () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(resizeCanvases, 140);
  });

  /* ---------- Общий цикл анимации фона ---------- */
  let lastT = performance.now();
  function frame(t) {
    const dt = Math.min(40, t - lastT) / 16.6667;
    lastT = t;
    drawStars(t);
    drawSnow(dt, t);
    if (!document.hidden) requestAnimationFrame(frame);
  }
  if (!reduceMotion) {
    requestAnimationFrame(frame);
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden) { lastT = performance.now(); requestAnimationFrame(frame); }
    });
  } else {
    drawStars(0);
  }

  /* ---------- Появление при скролле ---------- */
  const revealEls = $$('[data-reveal]');
  if ('IntersectionObserver' in window && !reduceMotion) {
    const io = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (entry.isIntersecting) {
          entry.target.classList.add('is-visible');
          io.unobserve(entry.target);
        }
      }
    }, { threshold: 0.12, rootMargin: '0px 0px -8% 0px' });
    revealEls.forEach((el) => io.observe(el));
  } else {
    revealEls.forEach((el) => el.classList.add('is-visible'));
  }

  /* ---------- Счётчики ---------- */
  const counters = $$('[data-count]');
  const animateCount = (el) => {
    const target = Number(el.dataset.count) || 0;
    if (reduceMotion || target === 0) { el.textContent = String(target); return; }
    const start = performance.now();
    const duration = 1500;
    const tick = (now) => {
      const p = Math.min(1, (now - start) / duration);
      const eased = 1 - Math.pow(1 - p, 3);
      el.textContent = String(Math.round(target * eased));
      if (p < 1) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  };
  if ('IntersectionObserver' in window) {
    const co = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (entry.isIntersecting) { animateCount(entry.target); co.unobserve(entry.target); }
      }
    }, { threshold: 0.5 });
    counters.forEach((el) => co.observe(el));
  } else {
    counters.forEach(animateCount);
  }

  /* ---------- Подсветка карточек и лёгкий наклон ---------- */
  if (window.matchMedia('(hover: hover)').matches && !reduceMotion) {
    $$('.spotlight').forEach((card) => {
      card.addEventListener('pointermove', (e) => {
        const rect = card.getBoundingClientRect();
        const px = (e.clientX - rect.left) / rect.width;
        const py = (e.clientY - rect.top) / rect.height;
        card.style.setProperty('--mx', `${(px * 100).toFixed(1)}%`);
        card.style.setProperty('--my', `${(py * 100).toFixed(1)}%`);
        if (card.hasAttribute('data-tilt')) {
          const rx = (0.5 - py) * 6;
          const ry = (px - 0.5) * 7;
          card.style.transform = `translateY(-6px) perspective(900px) rotateX(${rx.toFixed(2)}deg) rotateY(${ry.toFixed(2)}deg)`;
        }
      });
      card.addEventListener('pointerleave', () => {
        card.style.transform = '';
      });
    });
  }

  /* ---------- Параллакс hero ---------- */
  const heroVisual = $('[data-parallax]');
  const tiltCard = $('#tiltCard');
  if (heroVisual && tiltCard && window.matchMedia('(hover: hover)').matches && !reduceMotion) {
    let raf = 0, tx = 0, ty = 0, cx = 0, cy = 0;
    const apply = () => {
      raf = 0;
      cx += (tx - cx) * 0.12;
      cy += (ty - cy) * 0.12;
      tiltCard.style.transform = `rotateY(${(cx * 10).toFixed(2)}deg) rotateX(${(-cy * 8).toFixed(2)}deg) translateZ(0)`;
      if (Math.abs(tx - cx) > 0.001 || Math.abs(ty - cy) > 0.001) raf = requestAnimationFrame(apply);
    };
    window.addEventListener('pointermove', (e) => {
      tx = (e.clientX / window.innerWidth - 0.5) * 2;
      ty = (e.clientY / window.innerHeight - 0.5) * 2;
      if (!raf) raf = requestAnimationFrame(apply);
    }, { passive: true });
  }

  /* ---------- Тикер ника в hero ---------- */
  const heroNick = $('#heroNick');
  const heroNames = ['GlacierCobra25', 'SnowyWolf11', 'LunarFox31', 'FrostFox84', 'OldNick55'];
  if (heroNick && !reduceMotion) {
    let idx = 0;
    let charIdx = heroNames[0].length;
    let deleting = false;
    const typeTick = () => {
      const word = heroNames[idx];
      if (!deleting) {
        charIdx++;
        if (charIdx >= word.length) {
          charIdx = word.length;
          deleting = true;
          heroNick.textContent = word;
          setTimeout(typeTick, 2100);
          return;
        }
      } else {
        charIdx = Math.max(0, charIdx - 2);
        if (charIdx <= 0) {
          deleting = false;
          idx = (idx + 1) % heroNames.length;
          setTimeout(typeTick, 320);
          heroNick.textContent = '';
          return;
        }
      }
      heroNick.textContent = word.slice(0, charIdx);
      setTimeout(typeTick, deleting ? 45 : 85);
    };
    setTimeout(typeTick, 2400);
  }

  /* ---------- Демо: вкладки ---------- */
  const tabs = $$('.demo__tab');
  const panes = $$('.demo__pane');
  tabs.forEach((tab) => {
    tab.addEventListener('click', () => {
      tabs.forEach((t) => { t.classList.remove('is-active'); t.setAttribute('aria-selected', 'false'); });
      tab.classList.add('is-active');
      tab.setAttribute('aria-selected', 'true');
      const name = tab.dataset.tab;
      panes.forEach((p) => p.classList.toggle('is-active', p.dataset.pane === name));
      if (name === 'aura') startAura();
    });
  });

  /* ---------- Демо: живой ник ---------- */
  const nickInput = $('#nickInput');
  const nickApply = $('#nickApply');
  const tagName = $('#tagName');
  const chatName = $('#chatName');
  const tabName = $('#tabName');
  const nametagEl = $('#demoNametag');
  const validNick = /^[A-Za-z0-9_]{1,16}$/;

  function applyNick(raw) {
    const value = (raw || '').trim();
    if (!validNick.test(value)) {
      nickInput.classList.remove('shake');
      void nickInput.offsetWidth;
      nickInput.classList.add('shake');
      nickInput.style.borderColor = '#ff7a8a';
      setTimeout(() => { nickInput.style.borderColor = ''; }, 1200);
      return false;
    }
    tagName.textContent = value;
    chatName.textContent = value;
    tabName.textContent = value;
    // вторая строка чата (join-сообщение) тоже обновляется
    const joinLine = $('.chatmock__line--muted span');
    if (joinLine) joinLine.textContent = `${value} зашёл в игру`;
    [nametagEl, $('.chatmock'), $('.tabmock')].forEach((el) => {
      if (!el) return;
      el.classList.remove('pop');
      void el.offsetWidth;
      el.classList.add('pop');
    });
    heroNick && !reduceMotion && (heroNick.textContent = value);
    return true;
  }

  if (nickApply && nickInput) {
    nickApply.addEventListener('click', () => applyNick(nickInput.value));
    nickInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') applyNick(nickInput.value); });
    $$('.chip[data-nick]').forEach((chip) => chip.addEventListener('click', () => {
      nickInput.value = chip.dataset.nick;
      applyNick(chip.dataset.nick);
    }));
  }

  /* ---------- Демо: килаура ---------- */
  const auraCanvas = $('#auraCanvas');
  let auraMode = 'predict';
  let auraRaf = 0;
  let auraRunning = false;

  function drawAura(time) {
    if (!auraCanvas) return;
    const ctx = auraCanvas.getContext('2d');
    const W = auraCanvas.width;
    const H = auraCanvas.height;
    const t = time * 0.001;

    ctx.clearRect(0, 0, W, H);

    // сетка
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.045)';
    ctx.lineWidth = 1;
    for (let x = 0; x <= W; x += 40) { ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, H); ctx.stroke(); }
    for (let y = 0; y <= H; y += 40) { ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(W, y); ctx.stroke(); }

    // стена между игроком и целью
    const wallX = W * 0.46;
    const wallTop = H * 0.34;
    const grad = ctx.createLinearGradient(0, wallTop, 0, H);
    grad.addColorStop(0, 'rgba(127, 227, 255, 0.28)');
    grad.addColorStop(1, 'rgba(127, 227, 255, 0.05)');
    ctx.fillStyle = grad;
    ctx.fillRect(wallX - 13, wallTop, 26, H - wallTop);
    ctx.strokeStyle = 'rgba(127, 227, 255, 0.6)';
    ctx.strokeRect(wallX - 13, wallTop, 26, H - wallTop);

    // цель движется по синусоиде за стеной
    const cx = W * 0.74 + Math.sin(t * 0.9) * W * 0.09;
    const cy = H * 0.56 + Math.sin(t * 1.7 + 0.6) * H * 0.13;
    const vx = Math.cos(t * 0.9) * W * 0.09 * 0.9;
    const vy = Math.cos(t * 1.7 + 0.6) * H * 0.13 * 1.7;

    // предсказанная точка
    const lead = 0.42;
    const px = cx + vx * lead;
    const py = cy + vy * lead;

    const playerX = W * 0.16;
    const playerY = H * 0.62;

    // линия прицела
    const aimX = auraMode === 'predict' ? px : cx + Math.sin(t * 23) * 16 + Math.sin(t * 9) * 7;
    const aimY = auraMode === 'predict' ? py : cy + Math.cos(t * 27) * 14 + Math.cos(t * 11) * 6;

    ctx.save();
    ctx.setLineDash([6, 7]);
    ctx.strokeStyle = 'rgba(180, 242, 114, 0.55)';
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(playerX, playerY);
    ctx.lineTo(aimX, aimY);
    ctx.stroke();
    ctx.restore();

    // игрок
    ctx.fillStyle = 'rgba(180, 242, 114, 0.2)';
    ctx.strokeStyle = 'rgba(180, 242, 114, 0.95)';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(playerX, playerY, 18, 0, Math.PI * 2);
    ctx.fill(); ctx.stroke();
    ctx.fillStyle = '#d9ffb0';
    ctx.font = '600 11px "Cascadia Code", Consolas, monospace';
    ctx.textAlign = 'center';
    ctx.fillText('ВЫ', playerX, playerY + 38);

    // цель
    ctx.fillStyle = 'rgba(255, 91, 110, 0.18)';
    ctx.strokeStyle = '#ff6b7d';
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    ctx.arc(cx, cy, 17, 0, Math.PI * 2);
    ctx.fill(); ctx.stroke();
    // хитбокс-точки
    ctx.fillStyle = 'rgba(255, 255, 255, 0.75)';
    [[0, -10], [10, 4], [-10, 6], [2, 12]].forEach(([ox, oy]) => {
      ctx.beginPath(); ctx.arc(cx + ox, cy + oy, 1.8, 0, Math.PI * 2); ctx.fill();
    });

    // предсказанная позиция / прицел
    ctx.save();
    ctx.translate(aimX, aimY);
    ctx.rotate(t * 2.2);
    ctx.strokeStyle = auraMode === 'predict' ? '#b4f272' : '#7fe3ff';
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i < 4; i++) {
      ctx.rotate(Math.PI / 2);
      ctx.moveTo(11, 0); ctx.lineTo(20, 0);
    }
    ctx.stroke();
    ctx.restore();
    ctx.strokeStyle = auraMode === 'predict' ? '#b4f272' : '#7fe3ff';
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.arc(aimX, aimY, 17, 0, Math.PI * 2);
    ctx.stroke();

    // подпись
    ctx.textAlign = 'left';
    ctx.font = '700 12px "Cascadia Code", Consolas, monospace';
    ctx.fillStyle = auraMode === 'predict' ? '#b4f272' : '#7fe3ff';
    ctx.fillText(auraMode === 'predict' ? 'V6: ПРЕДИКТ → цель с опережением' : 'V6: ФАНТАЙМ → шум по видимым точкам', 18, 28);
    ctx.fillStyle = 'rgba(200, 215, 240, 0.7)';
    ctx.font = '500 11px "Cascadia Code", Consolas, monospace';
    ctx.fillText(`Δx ${(aimX - cx).toFixed(1).padStart(6)}  Δy ${(aimY - cy).toFixed(1).padStart(6)}`, 18, H - 16);

    if (auraRunning) auraRaf = requestAnimationFrame(drawAura);
  }

  function startAura() {
    if (!auraCanvas || reduceMotion) return;
    auraRunning = true;
    cancelAnimationFrame(auraRaf);
    auraRaf = requestAnimationFrame(drawAura);
  }

  const auraReady = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (entry.isIntersecting && $('.demo__pane.is-active')?.dataset.pane === 'aura') startAura();
      else if (!entry.isIntersecting) { auraRunning = false; cancelAnimationFrame(auraRaf); }
    }
  }, { threshold: 0.15 });
  if (auraCanvas) auraReady.observe(auraCanvas);

  $$('.segmented__btn').forEach((btn) => btn.addEventListener('click', () => {
    $$('.segmented__btn').forEach((b) => b.classList.remove('is-active'));
    btn.classList.add('is-active');
    auraMode = btn.dataset.aura;
    startAura();
  }));

  /* ---------- Демо: ракета ---------- */
  const rocketBtn = $('#rocketBtn');
  const rocket = $('#rocket');
  const rocketStage = $('#rocketStage');
  const rocketTarget = $('#rocketTarget');
  const rocketTrail = $('.rocket__trail');
  let rocketBusy = false;

  function launchRocket() {
    if (!rocket || rocketBusy || !rocketStage) return;
    rocketBusy = true;
    rocketStage.classList.remove('is-boost');
    rocketTarget.classList.remove('is-hit');
    rocket.style.transition = 'none';
    rocket.style.opacity = '1';
    rocket.style.left = '-60px';
    rocket.style.top = '50%';
    rocket.style.transform = 'translateY(-50%) rotate(-10deg)';
    rocketTrail.style.transition = 'none';
    rocketTrail.style.opacity = '1';
    rocketTrail.style.left = '0px';
    rocketTrail.style.top = 'calc(50% + 6px)';
    rocketTrail.style.width = '0px';

    const stageRect = rocketStage.getBoundingClientRect();
    const targetRect = rocketTarget.getBoundingClientRect();
    const targetCenterX = targetRect.left + targetRect.width / 2 - stageRect.left;
    const targetCenterY = targetRect.top + targetRect.height / 2 - stageRect.top;
    const travel = 760;
    const delay = 60;

    requestAnimationFrame(() => {
      setTimeout(() => {
        rocket.style.transition = `left ${travel}ms cubic-bezier(.35,.05,.6,1), top ${travel}ms cubic-bezier(.35,.05,.6,1), transform ${travel}ms linear`;
        rocket.style.left = `${targetCenterX - 17}px`;
        rocket.style.top = `${targetCenterY - 17}px`;
        rocket.style.transform = 'translateY(-50%) rotate(32deg) scale(0.82)';
        rocketTrail.style.transition = `width ${travel * 0.86}ms cubic-bezier(.35,.05,.6,1)`;
        rocketTrail.style.width = `${targetCenterX - 30}px`;
      }, delay);
    });

    setTimeout(() => {
      rocket.style.opacity = '0';
      rocketTrail.style.opacity = '0';
      rocketTarget.classList.add('is-hit');
      rocketStage.classList.add('is-boost');
    }, delay + travel - 30);

    setTimeout(() => {
      rocketStage.classList.remove('is-boost');
      rocketTarget.classList.remove('is-hit');
      rocketBusy = false;
    }, delay + travel + 2200);
  }
  if (rocketBtn) rocketBtn.addEventListener('click', launchRocket);
})();
