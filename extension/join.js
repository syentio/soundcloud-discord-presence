// "Listen along": the Discord button links to the track with #listen-along=<start>,
// the Unix second the friend's play-through started. Opening that link plays the
// track and seeks to (now - start), so you hear the same second they do.
// Runs in the page's own world at document_start: it must read the hash before
// SoundCloud's router does, and patch play() to get at the audio element.
(() => {
  const m = location.hash.match(/^#listen-along=(\d{9,11})$/);
  if (!m) return;
  const start = Number(m[1]);
  const now = () => Date.now() / 1000;
  // Anyone can craft such a link: only accept a start in the last 6 hours.
  if (!(start <= now() + 5 && now() - start < 6 * 3600)) return;
  history.replaceState(history.state, '', location.pathname + location.search);

  const target = location.pathname;
  const audio = new Set();
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () {
    audio.add(this);
    return play.apply(this, arguments);
  };

  const barPath = () => {
    const href = document.querySelector('.playbackSoundBadge__titleLink')?.getAttribute('href');
    return href && href.split('?')[0];
  };
  const isPlaying = () => !!document.querySelector('.playControls__play.playing');

  // The track page lives in a same-origin iframe; its big play button is the first
  // labelled button that isn't an icon button and shows no text. Labels are localised,
  // so don't match on them. Never fall back to "the first button": the next ones are
  // Like, Repost and Follow, which would change the listener's account.
  function pressPlay() {
    const doc = document.getElementById('__WEBI_IFRAME_PRELOADED__')?.contentDocument;
    const btn = [...(doc?.querySelectorAll('button[aria-label]') ?? [])].find(
      (b) => !b.classList.contains('MuiIconButton-root') && !b.innerText.trim(),
    );
    if (!btn) return;
    const win = doc.defaultView;
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup']) {
      btn.dispatchEvent(new (type.startsWith('pointer') ? win.PointerEvent : win.MouseEvent)(type, { bubbles: true }));
    }
    btn.click();
  }

  let lastPress = 0;
  const began = Date.now();
  const timer = setInterval(() => {
    if (Date.now() - began > 30000) return clearInterval(timer); // give up quietly
    const onTarget = barPath() === target;
    const el = [...audio].find((a) => !a.paused);
    if (onTarget && isPlaying() && el) {
      clearInterval(timer);
      const pos = now() - start;
      // Past the end means they've moved on; just let the track play from where it is.
      if (pos >= 0 && (!el.duration || pos < el.duration - 1)) el.currentTime = pos;
      return;
    }
    // Not playing the linked track yet: press its play button, at most every 3 s
    // so a slow page isn't toggled play/pause.
    if (Date.now() - lastPress > 3000 && !(onTarget && isPlaying())) {
      lastPress = Date.now();
      pressPlay();
    }
  }, 500);
})();
