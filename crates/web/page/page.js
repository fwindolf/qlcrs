// Draws the console and speaks the web socket commands of QLC+. Only QLCRS|SHOW, which brings the
// whole console, is our own.
"use strict";

const $ = (id) => document.getElementById(id);

// Text of the show only gets into the page as text, never as HTML.
function make(name, { on = {}, set = {}, data = {}, ...own } = {}, ...inside) {
  const element = Object.assign(document.createElement(name), own);
  Object.entries(on).forEach(([event, act]) => element.addEventListener(event, act));
  Object.entries(set).forEach(([key, value]) => element.setAttribute(key, value));
  Object.assign(element.dataset, data);
  element.append(...inside.filter((child) => child != null));
  return element;
}

// Texts

// The code has every text in English. TEXTS has them in the language of the browser.
const say = (text, values = {}) =>
  (TEXTS[text] ?? text).replace(/\{(\w+)\}/g, (name, key) => values[key] ?? name);

// What the engine and the server say comes in English. SAID has it with names in braces for what changes.
// As in crates/language, only what stands for some names is a message itself, and not a name of the user.
const PHRASES = ["error", "expected", "folder", "part", "right", "what"];
const TEMPLATES = SAID.map((said) => {
  const words = said.split(/\{\w+\}/).map((part) => part.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&"));
  return { said, names: said.match(/(?<=\{)\w+/g) ?? [], pattern: new RegExp(`^${words.join("(.+?)")}$`, "s") };
});

function heard(text, deepest = 4) {
  let best;
  for (const template of LANGUAGE === "en" ? [] : TEMPLATES) {
    const found = template.pattern.exec(text)?.slice(1);
    const length = found?.join("").length;
    // The one that explains most of the text.
    if (found && !(length >= best?.length)) best = { ...template, found, length };
  }
  if (!best) return text;
  const inside = (name, part) => (deepest && PHRASES.includes(name) ? heard(part, deepest - 1) : part);
  return say(best.said, Object.fromEntries(best.names.map((name, at) => [name, inside(name, best.found[at])])));
}

// Other names of devices are their own, also if they look like a message.
const deviceName = (name) => (/^(Default device|Device \d+)$/.test(name) ? heard(name) : name);

document.documentElement.lang = LANGUAGE;
for (const element of document.body.querySelectorAll("*")) {
  for (const name of ["title", "aria-label", "placeholder"]) {
    if (element.hasAttribute(name)) element.setAttribute(name, say(element.getAttribute(name)));
  }
  for (const part of element.childNodes) {
    if (part.nodeType === Node.TEXT_NODE && part.data.trim()) part.data = part.data.replace(part.data.trim(), () => say(part.data.trim()));
  }
}

// Connection

let socket;
let show;
let alertTimer;
let heardAt = 0;
// The program says something every second.
const LONGEST_SILENCE = 3000;

const isConnected = () => socket?.readyState === WebSocket.OPEN;

function send(...parts) {
  if (isConnected()) socket.send(parts.join("|"));
}

function tell(text, seconds, isFine = false) {
  clearTimeout(alertTimer);
  $("notice").classList.toggle("fine", isFine);
  $("words").textContent = text;
  $("notice").hidden = !text;
  if (seconds) alertTimer = setTimeout(() => tell(""), seconds * 1000);
}

// What an alert said is over, but not that the connection is lost.
const untell = () => isConnected() && tell("");

function setLost(isLost) {
  document.body.classList.toggle("lost", isLost);
  document.querySelectorAll("main").forEach((main) => (main.inert = isLost));
  if (isLost && $("ask").open) $("ask").close();
}

// A web socket does not tell why it is refused.
async function connectIfWelcome() {
  try {
    const answer = await fetch(location.pathname, { cache: "no-store" });
    if (answer.status === 401) return tell(say("This login is not valid any more. Reload the page to log in."));
  } catch {
    // Nobody is there yet.
  }
  connect();
}

function connect() {
  const scheme = location.protocol === "https:" ? "wss:" : "ws:";
  const own = (socket = new WebSocket(`${scheme}//${location.host}/qlcplusWS`));
  heardAt = Date.now();
  const lose = () => {
    if (own !== socket) return;
    socket = undefined;
    // Whoever has lost the network gets no answer to a goodbye either.
    own.close();
    // The engine has let go of everything.
    held.clear();
    tell(say("No connection to QLCrs. Trying again."));
    setLost(true);
    setTimeout(wasOpen ? connect : connectIfWelcome, 1000);
  };
  let wasOpen = false;
  own.onopen = () => {
    wasOpen = true;
    tell("");
    send("QLCRS", "SHOW");
    if (tab === "config") send("QLCRS", "SETTINGS");
  };
  own.onclose = lose;
  own.onmessage = (message) => {
    if (own !== socket) return;
    heardAt = Date.now();
    hear(message.data);
  };
  const watch = setInterval(() => {
    if (own !== socket) return clearInterval(watch);
    if (Date.now() - heardAt > LONGEST_SILENCE) lose();
  }, 500);
}

function hear(text) {
  const parts = text.split("|");
  if (parts[0] === "ALERT") {
    // What was chosen is not so.
    if (settings) drawSettings(true);
    return tell(heard(text.slice(6)), settings || tab !== "config" ? 6 : 0);
  }
  if (parts[0] === "QLCRS") {
    if (parts[1] === "SHOW") drawWhenFree(JSON.parse(text.slice(11)));
    else if (parts[1] === "SETTINGS") {
      settings = JSON.parse(text.slice(15));
      drawSettings();
    } else if (settings) drawSettings(); // What was in use may be free now.
    return;
  }
  if (parts[0] === "GM_VALUE") return showMaster(parts[1], parts[2]);
  if (parts[0] === "QLC+API") {
    if (parts[1] === "getChannelsValues") hearChannels(parts.slice(2));
    return;
  }
  widgets.get(parts[0])?.hear?.(parts[1], parts.slice(2));
}

// Fingers, a key and a note that is being written. What they hold must not be replaced, so a new console
// waits for their end.
const held = new Set();
let isOutdated = false;

function letGo(what) {
  held.delete(what);
  if (held.size || !isOutdated) return;
  isOutdated = false;
  // More may have changed since.
  send("QLCRS", "SHOW");
}

addEventListener("pointerdown", (event) => held.add(event.pointerId), true);
for (const end of ["pointerup", "pointercancel"]) {
  // After the handlers of the widgets.
  addEventListener(end, (event) => setTimeout(() => letGo(event.pointerId)), true);
}
// The list of a browser can swallow the end of a click.
addEventListener("pointermove", (event) => event.buttons || letGo(event.pointerId), true);

function drawWhenFree(next) {
  if (held.size) isOutdated = true;
  else draw(next);
}

function draw(next) {
  show = next;
  setLost(false);
  document.title = show.project ? `${show.project} - QLCrs` : "QLCrs";
  $("project").textContent = show.project ?? "";
  $("load").hidden = !show.mayOpen;
  if (!show.mayEdit) {
    settings = undefined;
    $("settings").hidden = true;
  }
  document.querySelectorAll("nav a").forEach((link) => {
    link.hidden = { desk: !show.mayDesk, keypad: !show.mayDesk, config: !show.mayEdit }[link.dataset.tab] ?? false;
  });
  drawConsole();
  drawUniverses();
}

// Tabs

const tab = { "/simpleDesk": "desk", "/keypad": "keypad", "/config": "config" }[location.pathname] ?? "console";
$(tab).hidden = false;
document.querySelector(`[data-tab=${tab}]`).setAttribute("aria-current", "page");

// Load a project

$("load").onclick = () => $("file").click();
$("file").onchange = () => {
  const [file] = $("file").files;
  if (!file) return;
  $("file").value = "";
  confirmed(say("Open {name}? It replaces the show that is running, for everybody.", file), say("Open"), () => upload("/loadProject", file));
};

function confirmed(question, yes, act) {
  $("question").textContent = question;
  $("yes").textContent = yes;
  $("ask").returnValue = "";
  $("ask").onclose = () => {
    if ($("ask").returnValue === "yes") act();
    else if (settings) drawSettings(true);
  };
  $("ask").showModal();
}

$("load-fixture").onclick = () => $("fixture").click();
$("fixture").onchange = async () => {
  const [file] = $("fixture").files;
  if (!file) return;
  $("fixture").value = "";
  load(file, "/loadFixture");
};

async function load(file, path) {
  const answer = await upload(path, file);
  if (answer?.ok) tell(say("{name} loaded", file), 6, true);
  if (answer?.status !== 409) return;
  untell();
  confirmed(say("{problem} Replace it? Shows that use it keep the one they have.", { problem: heard(answer.text) }), say("Replace"), () => load(file, "/replaceFixture"));
}

async function upload(path, file) {
  const form = new FormData();
  form.append("file", file);
  tell(say("Loading {name}", file), 0, true);
  try {
    const answer = await fetch(path, { method: "POST", body: form });
    const text = await answer.text();
    if (answer.ok) untell();
    else tell(heard(text), 10);
    return { ok: answer.ok, status: answer.status, text };
  } catch {
    tell(say("{name} was not sent.", file), 10);
  }
}

// Console

const widgets = new Map();
// Only this browser folds its frames, so that nobody else loses sight of theirs.
const folded = new Map();

// The value that comes back while somebody drags is an old one, and waits until the last one must be back.
const ECHO = 300;

function follower(element, set) {
  let isHeld = false;
  let last;
  element.addEventListener("pointerdown", () => {
    isHeld = true;
    last = undefined;
  });
  const end = () => {
    isHeld = false;
    setTimeout(() => !isHeld && last !== undefined && set(last), ECHO);
  };
  element.addEventListener("pointerup", end);
  element.addEventListener("pointercancel", end);
  return (value) => {
    if (isHeld) last = value;
    else {
      last = undefined;
      set(value);
    }
  };
}

// A mouse moves a fader to where it clicks. A finger moves it from where it is, and only up and down, because
// sideways it scrolls and must not change any light.
function drag(element, { low, high, isInverted, jumps, now, act }) {
  const SLOP = 6;
  let start;
  const limit = (value) => Math.round(Math.min(high, Math.max(low, value)));
  const up = () => (isInverted() ? -1 : 1);
  const jump = (event) => {
    const { top, height } = element.getBoundingClientRect();
    // The middle of the thumb does not get to the ends.
    const part = (event.clientY - top - 8) / Math.max(1, height - 16);
    act(limit(low + (isInverted() ? part : 1 - part) * (high - low)));
  };
  element.addEventListener("pointerdown", (event) => {
    if (event.button || start) return;
    element.setPointerCapture(event.pointerId);
    const isMouse = event.pointerType === "mouse";
    start = { id: event.pointerId, x: event.clientX, y: event.clientY, value: now(), moves: isMouse, jumps: isMouse && jumps };
    if (start.jumps) jump(event);
  });
  element.addEventListener("pointermove", (event) => {
    if (event.pointerId !== start?.id) return;
    if (start.jumps) return jump(event);
    if (!start.moves) {
      const [across, along] = [Math.abs(event.clientX - start.x), Math.abs(event.clientY - start.y)];
      if (along < SLOP || along < across) return;
      // So that it does not jump by the slop.
      Object.assign(start, { moves: true, y: event.clientY });
    }
    const length = jumps ? element.clientHeight : 200;
    act(limit(start.value + ((start.y - event.clientY) / Math.max(1, length)) * (high - low) * up()));
  });
  const end = (event) => {
    if (event.pointerId === start?.id) start = undefined;
  };
  element.addEventListener("pointerup", end);
  element.addEventListener("pointercancel", end);
}

// A slider of the browser for the look, the keys and screen readers, in a track for pointers.
function dress(input, act) {
  const track = make("div", { className: "track" });
  input.replaceWith(track);
  track.append(input);
  const isInverted = () => Boolean(input.closest(".inverted"));
  input.oninput = () => act(input.value);
  drag(track, {
    low: Number(input.min), high: Number(input.max), isInverted, jumps: true,
    now: () => Number(input.value),
    act: (value) => {
      if (Number(input.value) === value) return;
      input.value = value;
      act(value);
    },
  });
  track.input = input;
  track.follow = follower(track, (value) => (input.value = value));
  return track;
}

function slider(value, low, high, name, act) {
  return dress(make("input", { type: "range", min: low, max: high, value, set: { "aria-label": name } }), act);
}

const master = dress($("master").querySelector("input"), (value) => send("GM_VALUE", value));

function showMaster(value, text) {
  master.follow(value);
  $("master").querySelector("output").textContent = text;
}

function drawConsole() {
  const board = $("board");
  const place = [board.scrollLeft, board.scrollTop];
  const [, value, text] = show.master.split("|");
  $("master").hidden = show.masterHidden;
  $("master").classList.toggle("inverted", show.masterInverted);
  showMaster(value, text);
  const lists = new Map([...widgets].map(([id, widget]) => [id, widget.scroll?.scrollTop]));
  widgets.clear();
  for (const face of show.widgets) widgets.set(String(face.id), new Widget(face));
  const roots = [];
  const layers = [...widgets.values()].sort((a, b) => a.face.layer - b.face.layer);
  for (const widget of layers) {
    const parent = widgets.get(String(widget.face.parent));
    (parent?.element ?? { append: (root) => roots.push(root) }).append(widget.element);
    for (const text of widget.face.said) {
      const parts = text.split("|");
      widget.hear?.(parts[1], parts.slice(2));
    }
  }
  widgets.forEach((widget) => widget.turnOff());
  board.replaceChildren(...roots);
  board.scrollTo(...place);
  for (const [id, { scroll, showCurrent }] of widgets) {
    if (!scroll) continue;
    if (lists.get(id) === undefined) showCurrent();
    else scroll.scrollTop = lists.get(id);
  }
  const fits = board.scrollWidth <= board.clientWidth && board.scrollHeight <= board.clientHeight;
  $("move").hidden = tab !== "console" || fits;
  // Nobody could leave it without the button.
  if (fits) setMoving(false);
}

addEventListener("resize", () => show && !held.size && drawConsole());

// A finger on a button is a press, so scrolling a full console needs a way that changes no light.
function setMoving(moves) {
  $("board").classList.toggle("moving", moves);
  $("move").ariaPressed = String(moves);
}
$("move").onclick = () => setMoving(!$("board").classList.contains("moving"));

class Widget {
  constructor(face) {
    this.face = face;
    this.id = face.id;
    const [x, y, width, height] = face.area;
    const element = make("div", { className: `widget ${face.kind}`, title: face.kind === "frame" ? "" : face.caption });
    this.element = element;
    Object.assign(element.style, {
      left: `${x}px`, top: `${y}px`, width: `${width}px`, height: `${height}px`,
    });
    element.classList.toggle("page", face.isPage);
    // In shows from QLC+ 4, the page itself has no size.
    if (face.isPage && !width) {
      Object.assign(element.style, { width: `${show.width}px`, height: `${show.height}px` });
    }
    if (face.font) element.style.font = face.font;
    if (face.background) {
      element.style.setProperty("--behind", face.background);
      element.style.setProperty("--text", readable(face.background));
    }
    if (face.foreground) element.style.setProperty("--text", face.foreground);
    if (face.picture) element.append(this.picture("picture"));
    this[face.kind]?.(face.own ?? {});
  }

  picture(part) {
    return make("img", { className: "behind", src: `/${part}/${this.id}?${show.number}`, alt: "" });
  }

  send(...parts) {
    send(this.id, ...parts);
  }

  // Whether the frame around it is turned off, or one around that.
  isOff() {
    for (let widget = this; widget; widget = widgets.get(String(widget.face.parent))) {
      if (widget.face.kind === "frame" && !widget.face.own.enabled) return true;
    }
    return false;
  }

  turnOff() {
    if (this.face.kind === "frame") return;
    const off = this.isOff();
    this.element.classList.toggle("off", off);
    this.element.inert = off;
  }

  label() {
    this.element.classList.add("centre");
    this.element.append(make("span", { textContent: this.face.caption }));
  }

  // As in QLC+, they only work in the window.
  dial() {
    this.label();
    this.element.classList.add("missing");
    this.element.append(make("span", { textContent: say("Not in the browser") }));
  }

  pad() {
    this.dial();
  }

  button({ icon }) {
    const { element } = this;
    element.classList.add("centre");
    element.tabIndex = 0;
    element.setAttribute("role", "button");
    if (!this.face.caption) element.ariaLabel = say("Button {id}", this);
    if (icon) element.append(this.picture("icon"));
    element.append(make("span", { textContent: this.face.caption }));
    // The fingers and keys that are on it.
    const down = new Set();
    const press = (by) => {
      if (!down.size) this.send(255);
      down.add(by);
      held.add(element);
    };
    const release = (by) => {
      if (!down.delete(by) || down.size) return;
      this.send(0);
      letGo(element);
    };
    element.onpointerdown = (event) => {
      if (event.button) return;
      element.setPointerCapture(event.pointerId);
      press(event.pointerId);
    };
    element.onpointerup = element.onpointercancel = (event) => release(event.pointerId);
    element.onblur = () => [...down].forEach(release);
    element.onkeydown = (event) => {
      if (event.key !== " " && event.key !== "Enter") return;
      event.preventDefault();
      if (!event.repeat) press(event.code);
    };
    element.onkeyup = (event) => release(event.code);
    element.oncontextmenu = (event) => event.preventDefault();
    this.hear = (what, [state]) => {
      if (what !== "BUTTON") return;
      element.dataset.state = state;
      // Mixed if something else has started it.
      element.ariaPressed = { 255: "true", 127: "mixed" }[state] ?? "false";
    };
  }

  slider({ low, high, knob, inverted }) {
    const { element, face } = this;
    const output = make("output");
    const name = make("span", { className: "name", textContent: face.caption });
    element.classList.add("fader");
    element.classList.toggle("inverted", inverted);
    const title = face.caption || say("Slider {id}", this);
    const track = slider(low, low, high, title, (value) => this.send(value));
    const wheel = make("div", { className: "dial", tabIndex: 0 });
    let at = low;
    const turn = (value) => {
      at = value;
      wheel.setAttribute("aria-valuenow", value);
      const part = (value - low) / Math.max(1, high - low);
      wheel.style.setProperty("--part", inverted ? 1 - part : part);
    };
    if (knob) {
      element.classList.add("knob");
      makeKnob(wheel, { low, high, name: title, inverted }, () => at, (value) => {
        turn(value);
        this.send(value);
      });
    }
    element.append(output, knob ? wheel : track, name);
    const follow = knob ? follower(wheel, turn) : track.follow;
    this.hear = (what, [value, text]) => {
      if (what !== "SLIDER") return;
      output.textContent = text;
      (knob ? wheel : track.input).setAttribute("aria-valuetext", text);
      follow(Number(value));
    };
  }

  clock({ runs }) {
    const { element } = this;
    element.classList.add("centre");
    const text = make("span");
    element.append(text);
    if (runs) {
      // As in the window: a click starts and pauses it, the right button resets it.
      element.tabIndex = 0;
      element.setAttribute("role", "button");
      element.ariaLabel = this.face.caption || say("Clock");
      element.title = say("Click to start or pause, right-click to reset");
      element.onclick = () => this.send("S");
      element.onkeydown = (event) => {
        if (event.key !== " " && event.key !== "Enter") return;
        event.preventDefault();
        if (!event.repeat) this.send("S");
      };
      element.oncontextmenu = (event) => {
        event.preventDefault();
        this.send("R");
      };
    }
    this.hear = (what, [time]) => {
      if (what !== "CLOCK") return;
      const two = (number) => String(Math.floor(number)).padStart(2, "0");
      text.textContent = `${two(time / 3600)}:${two((time / 60) % 60)}:${two(time % 60)}`;
    };
  }

  triggers() {
    const { element } = this;
    element.classList.add("centre");
    const button = make("button", { textContent: this.face.caption || say("Audio Triggers") });
    button.onclick = () => this.send(button.ariaPressed === "true" ? 0 : 255);
    element.append(button);
    this.hear = (what, [value]) => {
      if (what !== "AUDIOTRIGGERS") return;
      button.ariaPressed = String(value !== "0");
      button.style.borderColor = value !== "0" ? "var(--on)" : "";
    };
  }

  frame({ solo, header, enableButton, collapsed, pages, enabled }) {
    const { element, face, id } = this;
    element.classList.toggle("solo", solo);
    this.page = 0;
    const title = make("span", { className: "name" });
    const turn = make("button", { textContent: say("Off"), title: say("Enable or disable this frame") });
    const name = () => {
      const page = pages?.[this.page];
      const parts = [face.caption, pages && (page || say("Page {number}", { number: this.page + 1 }))];
      title.textContent = parts.filter(Boolean).join(" - ");
      turn.textContent = face.own.enabled ? say("On") : say("Off");
      turn.ariaPressed = String(face.own.enabled);
    };
    if (!face.isPage) {
      const fold = () => {
        const now = !element.classList.contains("collapsed");
        folded.set(id, now);
        show_fold(now);
      };
      const arrow = make("button", { onclick: fold });
      const show_fold = (now) => {
        element.classList.toggle("collapsed", now);
        arrow.textContent = now ? "+" : "−";
        arrow.ariaLabel = now ? say("Expand") : say("Collapse");
      };
      show_fold(folded.get(id) ?? collapsed);
      turn.onclick = () => this.send("FRAME_DISABLE", face.own.enabled ? 0 : 1);
      const page = (text, label, command) =>
        make("button", { className: "turn", textContent: text, ariaLabel: label, onclick: () => this.send(command) });
      element.append(make("div", { className: header ? "head" : "head folded" },
        arrow, title, enableButton ? turn : null,
        pages && page("‹", say("Previous page"), "PREV_PG"), pages && page("›", say("Next page"), "NEXT_PG")));
    }
    name();
    this.hear = (what, [value]) => {
      if (what === "FRAME") {
        this.page = Number(value);
        for (const widget of widgets.values()) {
          if (widget.face.parent === id) {
            widget.element.hidden = (pages && widget.face.page !== this.page) || widget.face.own?.open === false;
          }
        }
      } else if (what === "FRAME_DISABLE") {
        face.own.enabled = value === "0";
        widgets.forEach((widget) => widget.turnOff());
      }
      name();
    };
    element.hidden = face.own.open === false;
  }

  cues({ cues, top }) {
    const { element } = this;
    let current = -1;
    const body = make("tbody");
    cues.forEach((cue, at) => {
      const note = make("td", { textContent: cue[4] });
      if (show.mayEdit) {
        note.title = say("Double-click to write a note");
        note.ondblclick = () => this.writeNote(note, at);
      }
      const cells = [at + 1, ...cue.slice(0, 4)].map((text) => make("td", { textContent: text }));
      const row = make("tr", {}, ...cells, note);
      row.tabIndex = 0;
      row.onclick = (event) => {
        // A double click on a note would start the cue, too.
        if (!(show.mayEdit && note.contains(event.target))) this.send("STEP", at);
      };
      row.onkeydown = (event) => {
        if (event.target !== row || (event.key !== " " && event.key !== "Enter")) return;
        event.preventDefault();
        if (!event.repeat) this.send("STEP", at);
      };
      body.append(row);
    });
    const titles = ["#", say("Name"), say("Fade In"), say("Fade Out"), say("Duration"), say("Notes")];
    const head = make("thead", {}, make("tr", {}, ...titles.map((text) => make("th", { textContent: text }))));
    const scroll = make("div", { className: "scroll" }, make("table", {}, head, body));
    this.scroll = scroll;
    // Only the list moves, not the console under a finger.
    this.showCurrent = () => {
      const row = body.rows[current];
      if (!row) return;
      const above = row.offsetTop - head.offsetHeight;
      const below = row.offsetTop + row.offsetHeight - scroll.clientHeight;
      if (scroll.scrollTop > above) scroll.scrollTop = above;
      else if (scroll.scrollTop < below) scroll.scrollTop = below;
    };
    const button = (label, command) =>
      make("button", { ariaLabel: label, title: label, onclick: () => this.send(command) });
    const play = button(say("Play"), "PLAY");
    const stop = button(say("Stop"), "STOP");
    const back = button(say("Previous cue"), "PREV");
    const next = button(say("Next cue"), "NEXT");
    [back.textContent, next.textContent] = ["⏮︎", "⏭︎"];
    const signs = { play: [say("Play"), "▶︎"], pause: [say("Pause"), "⏸︎"], stop: [say("Stop"), "⏹︎"] };
    const paint = (button, picture, blinks) => {
      const [label, sign] = signs[picture.replace(/^player_|\.png$/g, "")] ?? signs.play;
      button.textContent = sign;
      button.ariaLabel = button.title = label;
      button.classList.toggle("blinks", blinks === "1");
    };
    paint(play, "player_play.png", "0");
    paint(stop, "player_stop.png", "0");
    const ends = ["above", "below"].map((end) => make("span", { className: `end ${end}` }));
    const parts = ["", ""].map(() => make("span"));
    const fader = top && slider(0, 0, top, say("Side fader"), (value) => this.send("CUE_SIDECHANGE", value));
    if (top) {
      element.append(make("div", { className: "fader" }, parts[0], ends[0], fader, ends[1], parts[1]));
    }
    element.append(make("div", { className: "rows" }, scroll,
      make("div", { className: "play" }, play, stop, back, next)));
    this.hear = (what, values) => {
      if (what === "CUE") {
        body.rows[current]?.removeAttribute("aria-current");
        current = Number(values[0]);
        body.rows[current]?.setAttribute("aria-current", "true");
        this.showCurrent();
      } else if (what === "CUE_CHANGE") {
        paint(play, values[0], values[1]);
        paint(stop, values[2], values[3]);
        element.classList.toggle("plays", !/play\.png$/.test(values[0]) || values[1] === "1");
      } else if (what === "CUE_SIDECHANGE" && top) {
        const [above, below, first, second, onTop, value, steps] = values;
        [parts[0].textContent, parts[1].textContent] = [above, below];
        [ends[0].textContent, ends[1].textContent] = [first, second];
        ends.forEach((end, at) => {
          const isCurrent = steps === "1" || (at === 0) === (onTop === "1");
          end.classList.toggle("current", Boolean(end.textContent) && isCurrent);
          end.classList.toggle("next", Boolean(end.textContent) && !isCurrent);
        });
        fader.follow(value);
      }
    };
  }

  writeNote(cell, at) {
    // A double click in the field comes here, too.
    if (cell.querySelector("input")) return;
    const old = cell.textContent;
    held.add(cell);
    const input = make("input", { value: old, ariaLabel: say("Notes") });
    const end = (text) => {
      input.onblur = null;
      cell.textContent = text;
      // Somebody may have moved the cues since this console was drawn.
      if (text !== old) send("QLCRS", "NOTE", show.number, this.face.own.function, at, text);
      letGo(cell);
    };
    input.onblur = () => end(input.value);
    input.onkeydown = (event) => {
      if (event.key === "Enter") end(input.value);
      if (event.key === "Escape") end(old);
    };
    cell.replaceChildren(input);
    input.focus();
  }

  matrix({ fader, named, patterns, colours, controls }) {
    const { element, face } = this;
    const level = fader && slider(0, 0, 255, face.caption, (value) => this.send("MATRIX_SLIDER_CHANGE", value));
    if (level) element.append(make("div", { className: "fader" }, level));
    const rest = make("div", { className: "rest" });
    if (named) rest.append(make("span", { textContent: face.caption }));
    const pickers = new Map(colours.map((at) => {
      const picker = make("input", { type: "color", ariaLabel: say("Colour {number}", { number: at + 1 }) });
      picker.oninput = () =>
        this.send("MATRIX_COLOR_CHANGE", `COLOR_${at + 1}`, parseInt(picker.value.slice(1), 16));
      // It only follows others without the focus.
      picker.onchange = () => picker.blur();
      return [at + 1, picker];
    }));
    if (pickers.size) rest.append(make("div", { className: "row" }, ...pickers.values()));
    const choice = patterns && make("select", { ariaLabel: say("Pattern") },
      ...show.patterns.map((name) => make("option", { value: name, textContent: patternName(name) })));
    if (choice) {
      choice.onchange = () => this.send("MATRIX_COMBO_CHANGE", choice.value);
      rest.append(choice);
    }
    rest.append(make("div", { className: "row" }, ...controls.map((control, at) => {
      // QLC+ counts them from 30.
      const number = at + 30;
      if (control.knob) {
        return make("label", {}, control.knob,
          slider(0, 0, 255, control.knob, (value) => this.send("MATRIX_KNOB", number, value)));
      }
      const button = make("button", { textContent: control.text === "Reset" ? say("Reset") : control.text ?? "", onclick: () => this.send("MATRIX_PUSHBUTTON", number) });
      if (control.colour) {
        button.style.background = control.colour;
        button.ariaLabel = control.colour;
      }
      return button;
    })));
    element.append(rest);
    this.hear = (what, [value]) => {
      if (what === "MATRIX_SLIDER") level?.follow?.(value);
      else if (what === "MATRIX_COMBO" && choice) choice.value = value;
      else if (what.startsWith("MATRIX_COLOR_")) {
        const picker = pickers.get(Number(what.slice(13)));
        if (picker && document.activeElement !== picker) picker.value = value;
      }
    };
  }
}

// The names of the patterns of QLC+ itself. Those of scripts are their own.
const patternName = (name) =>
  ({ "Plain Color": say("Plain Color"), Text: say("Text"), Image: say("Image"), "Audio Spectrum": say("Audio Spectrum") })[name] ?? name;

function makeKnob(wheel, { low, high, name, inverted }, now, act) {
  const up = inverted ? -1 : 1;
  for (const [key, value] of Object.entries({ role: "slider", "aria-label": name, "aria-valuemin": low, "aria-valuemax": high })) {
    wheel.setAttribute(key, value);
  }
  drag(wheel, { low, high, isInverted: () => inverted, jumps: false, now, act });
  wheel.onkeydown = (event) => {
    const change = { ArrowUp: up, ArrowRight: up, ArrowDown: -up, ArrowLeft: -up, PageUp: 10 * up, PageDown: -10 * up }[event.key];
    if (!change) return;
    event.preventDefault();
    act(Math.min(high, Math.max(low, now() + change)));
  };
}

// Black or white, whichever can be read better.
function readable(colour) {
  const [red, green, blue] = [1, 3, 5].map((at) => parseInt(colour.slice(at, at + 2), 16));
  return red * 0.299 + green * 0.587 + blue * 0.114 > 140 ? "#000" : "#fff";
}

// Simple Desk

const PAGE = 32;
const UNIVERSE = 512;
const KINDS = ["Int", "Col", "Gobo", "Spd", "Pan", "Tilt", "Shut", "Pri", "Beam", "Eff", "Mnt"];
let page = 0;

const universe = () => Number($("universe").value || 1);
const ask = (first, count) => send("QLC+API", "getChannelsValues", universe(), first, count);
const channel = (number) => (universe() - 1) * UNIVERSE + number;

function drawUniverses() {
  const chosen = $("universe").value || "1";
  $("universe").replaceChildren(...show.universes.map((name, at) =>
    make("option", { textContent: name, value: at + 1, selected: String(at + 1) === chosen })));
  if (tab === "desk") showPage(page);
}

function showPage(next) {
  const pages = UNIVERSE / PAGE;
  page = (next + pages) % pages;
  $("page").textContent = page + 1;
  ask(page * PAGE + 1, PAGE);
}

$("universe").onchange = () => showPage(0);
$("previous").onclick = () => showPage(page - 1);
$("next").onclick = () => showPage(page + 1);
$("reset").onclick = () => {
  send("QLC+API", "sdResetUniverse", universe());
  showPage(0);
};
// The desk also moves in the window, in other browsers and by the functions.
setInterval(() => {
  if (tab === "desk" && !held.size && !document.hidden) ask(page * PAGE + 1, PAGE);
}, 500);

const faders = new Map();

function hearChannels(parts) {
  if (tab === "keypad") return finishKeypad(parts);
  const all = [];
  for (let at = 0; at + 2 < parts.length; at += 3) {
    all.push({ number: Number(parts[at]), value: parts[at + 1], kind: parts[at + 2] });
  }
  // Another page was opened since.
  if (all[0]?.number !== page * PAGE + 1) return;
  const look = JSON.stringify([universe(), all.map(({ number, kind }) => [number, kind])]);
  if (look !== $("channels").dataset.look) {
    $("channels").dataset.look = look;
    faders.clear();
    $("channels").replaceChildren(...all.map(channelFader));
  }
  for (const { number, value } of all) faders.get(number)(value);
}

function channelFader({ number, kind }) {
  const output = make("output");
  const track = slider(0, 0, 255, say("Channel {channel}", { channel: number }), (value) => {
    output.textContent = value;
    send("CH", channel(number), value);
  });
  faders.set(number, follower(track, (value) => (output.textContent = track.input.value = value)));
  const [group, colour] = kind.split(".");
  const mark = make("div", { className: "kind", textContent: kind && !colour?.replace("#000000", "") ? KINDS[group] ?? "" : "" });
  if (colour && colour !== "#000000") mark.style.background = colour;
  const reset = make("button", {
    textContent: "×", ariaLabel: say("Reset channel {number}", { number }),
    onclick: () => send("QLC+API", "sdResetChannel", channel(number)),
  });
  return make("div", { className: "fader" }, mark, output, track, make("span", { textContent: number }), reset);
}

// Keypad. It also takes the letters of QLC+: A for AT, T for THRU, B for BY

const line = $("line");
const KEYS = [
  ["7", "7"], ["8", "8"], ["9", "9"], ["AT", " AT "],
  ["4", "4"], ["5", "5"], ["6", "6"], ["THRU", " THRU "],
  ["1", "1"], ["2", "2"], ["3", "3"], ["FULL", " AT 255"],
  ["-%", " AT -"], ["0", "0"], ["+%", " AT +"], ["ZERO", " AT 0"],
];
const key = (text, act, size = "") => make("button", { type: "button", className: size, textContent: text, onclick: act });
$("keys").append(
  ...KEYS.map(([text, letters]) => key(text, () => (line.value += letters))),
  key("ENTER", enter, "wide"), key("BY", () => (line.value += " BY ")),
  key(say("Clear"), () => (line.value = ""), "half"),
  key(say("Reset channels"), resetChannels, "half"),
  key(say("Reset universe 1"), () => send("QLC+API", "sdResetUniverse", 1), "apart"),
);
$("command").onsubmit = (event) => {
  event.preventDefault();
  enter();
};

// "1T10B2" becomes 1, 3, 5, 7, 9.
function range(text) {
  const parts = /^(\d+)(?:T(\d+)(?:B(\d+))?)?$/.exec(text);
  if (!parts) return [];
  const [first, last, step] = [parts[1], parts[2] ?? parts[1], parts[3] ?? 1].map(Number);
  const all = [];
  for (let at = first; at <= last && step && all.length < UNIVERSE; at += step) all.push(at);
  return all;
}

const LETTERS = { THRU: "T", FULL: "A255", ZERO: "A0", AT: "A", BY: "B" };
const typed = () =>
  line.value.toUpperCase().replaceAll(/\s/g, "").replaceAll(/THRU|FULL|ZERO|AT|BY/g, (word) => LETTERS[word]);
let asked;

function enter() {
  const [where, what] = typed().split("A");
  const channels = range(where).filter((number) => number > 0);
  const change = /^([+-])(\d+)$/.exec(what ?? "");
  const values = /^(\d+)(?:T(\d+))?$/.exec(what ?? "");
  if (!channels.length || !(change || values)) {
    return tell(say("Type for example 1 THRU 10 AT 255, or 5 AT +10."), 6);
  }
  line.value = "";
  untell();
  if (change) {
    // In percent of the whole range, from what the channels have now.
    asked = { channels, change: Math.trunc(Number(change[1] + change[2]) * 2.55) };
    return send("QLC+API", "getChannelsValues", 1, 1, UNIVERSE);
  }
  const [from, to] = [values[1], values[2] ?? values[1]].map(Number);
  channels.forEach((number, at) => {
    const part = channels.length > 1 ? at / (channels.length - 1) : 0;
    send("CH", number, Math.min(255, Math.round(from + (to - from) * part)));
  });
}

function finishKeypad(parts) {
  if (!asked) return;
  for (const number of asked.channels.filter((number) => number <= UNIVERSE)) {
    const value = Number(parts[(number - 1) * 3 + 1]) + asked.change;
    send("CH", number, Math.min(255, Math.max(0, value)));
  }
  asked = undefined;
}

function resetChannels() {
  const channels = range(typed().split("A")[0]);
  if (!channels.length) return tell(say("Type the channel to reset, for example 1 THRU 10."), 6);
  line.value = "";
  channels.forEach((number) => send("QLC+API", "sdResetChannel", number));
}

// Configuration

let settings;
const LEVELS = [[10, say("Virtual Console")], [20, say("Virtual Console and Simple Desk")], [100, say("Everything")]];

// Without an answer of the browser, it may be open.
const mayBeOpen = (list) => !CSS.supports("selector(:open)") || list.matches(":open");

// What must not be replaced: a field that somebody writes in, and a list that is open.
function inUse() {
  const now = document.activeElement;
  if (now.matches("input:not([type=checkbox])")) return now;
  return now.matches("select") && mayBeOpen(now) && now !== chosen ? now : undefined;
}

// Puts `next` in the place of `old`, except for the control in use. Rows of users are told apart by name.
function renew(old, next, used) {
  if (old === used) return;
  const kept = [...old.childNodes].find((child) => child.contains(used));
  const places = [...next.childNodes];
  const key = kept?.dataset?.key;
  const at = key === undefined ? [...old.childNodes].indexOf(kept) : places.findIndex((place) => place.dataset.key === key);
  if (!kept || !places[at]) return old.replaceWith(next);
  [...old.childNodes].forEach((child) => child === kept || child.remove());
  kept.before(...places.slice(0, at));
  kept.after(...places.slice(at + 1));
  renew(kept, places[at], used);
}

// A part is only drawn again if it is another one.
function part(id, content, isForced, draw) {
  const element = $(id);
  const look = JSON.stringify(content);
  if (!isForced && element.dataset.look === look) return;
  const now = element.contains(document.activeElement) ? document.activeElement : undefined;
  const used = now && inUse();
  const written = [...element.querySelectorAll("input[type=password]")].filter((field) => field.value && field !== used);
  const next = element.cloneNode();
  next.append(...draw(content));
  if (used) renew(element, next, used);
  else element.replaceChildren(...next.childNodes);
  // Otherwise it is drawn again once the control is free.
  element.dataset.look = used ? "" : look;
  const same = (field) => [...element.querySelectorAll("select, input, button")].find((other) => other.ariaLabel === field.ariaLabel);
  for (const field of written) if (same(field)) same(field).value = field.value;
  if (now && !now.isConnected) same(now)?.focus();
}

let chosen;
function drawSettings(isForced = false) {
  const { universes, profiles, sound, soundProblem, users } = settings;
  $("settings").hidden = false;
  part("universes", { universes, profiles }, isForced, universeRows);
  part("sound", { sound, soundProblem }, isForced, soundLists);
  $("users").hidden = !users;
  if (users) {
    $("nobody").hidden = users.areAsked;
    part("people", users.list, isForced, userRows);
    if (added && users.list.some(({ name }) => name === added)) {
      added = undefined;
      $("add").reset();
    }
  }
  chosen = undefined;
}

// A list changes the show at once, so a key only opens it. Otherwise each step through it would count.
function opensOnly(list) {
  list.addEventListener("keydown", (event) => {
    const isLetter = event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.metaKey && !event.altKey;
    if (!isLetter && !/^(Arrow|Page)|^(Home|End)$/.test(event.key)) return;
    if (CSS.supports("selector(:open)") && list.matches(":open")) return;
    event.preventDefault();
    list.showPicker?.();
  });
}

function choice(name, options, act) {
  const list = make("select", { ariaLabel: name }, ...options.map(({ text, value, isChosen, why }) =>
    make("option", { textContent: why ? `${text} (${heard(why)})` : text, value, selected: isChosen, disabled: Boolean(why) && !isChosen })));
  // Long names of devices can differ at the end.
  list.title = list.selectedOptions[0]?.textContent ?? "";
  list.onchange = () => {
    chosen = list;
    act(list.value);
  };
  opensOnly(list);
  return list;
}

const problem = (text) => make("div", { className: "problem", textContent: text });

const ROLES = [say("Input"), say("Output"), say("Feedback")];

const titled = (...titles) => make("thead", {}, make("tr", {}, ...titles.map((text) => make("th", { textContent: text }))));

function universeRows({ universes, profiles }) {
  const rows = universes.map((universe, id) => {
    const lists = universe.lists.map((devices, at) => {
      const role = ["INPUT", "OUTPUT", "FB"][at];
      const title = say("{role} of {universe}", { role: ROLES[at], universe: universe.name });
      if (at === 1 && universe.outputs > 1) {
        return make("td", { data: { title: ROLES[at] }, textContent: say("{outputs} outputs, change them in the window", universe) });
      }
      const options = devices.map(({ name, ...device }) => ({ text: deviceName(name), ...device }));
      const none = { text: say("None"), value: "", isChosen: !devices.some((device) => device.isChosen) };
      return make("td", { data: { title: ROLES[at] } }, choice(title, [none, ...options], (value) =>
        value ? send("QLCRS", "CONNECT", id, role, value) : send("QLC+IO", role, id, "None", -1)));
    });
    const names = [{ text: say("None"), value: "None", isChosen: !universe.profile }]
      .concat(profiles.map((name) => ({ text: name, value: name, isChosen: name === universe.profile })));
    // The library may not have it, or not yet.
    if (universe.profile && !profiles.includes(universe.profile)) names.push({ text: universe.profile, value: universe.profile, isChosen: true });
    const profile = choice(say("Profile of {name}", universe), names, (name) => send("QLC+IO", "PROFILE", id, name));
    profile.disabled = !universe.hasInput;
    const passes = make("input", {
      type: "checkbox", checked: universe.passes, ariaLabel: say("Passthrough of {name}", universe),
      onchange: () => send("QLC+IO", "PASSTHROUGH", id, passes.checked),
    });
    const name = make("td", { className: "name" }, universe.name, ...universe.problems.map((text) => problem(heard(text))));
    const [input, output, feedback] = lists;
    return make("tr", {}, name, input, output, feedback, make("td", { data: { title: say("Profile") } }, profile), make("td", { data: { title: say("Passthrough") } }, passes));
  });
  return [titled(say("Universe"), ...ROLES, say("Profile"), say("Passthrough")), make("tbody", {}, ...rows)];
}

function soundLists({ sound, soundProblem }) {
  const lists = sound.map((devices, at) => {
    const title = ROLES[at];
    const options = devices.map(({ name, ...device }) => ({ text: deviceName(name), ...device }));
    const list = choice(title, options, (value) => send("QLC+IO", ["AUDIOIN", "AUDIOOUT"][at], value));
    const missing = devices.filter(({ isChosen, why }) => isChosen && why).map(({ name }) => problem(`${deviceName(name)}: ${heard("Not plugged in")}`));
    return make("label", {}, title, list, ...missing);
  });
  return soundProblem ? [...lists, problem(heard(soundProblem))] : lists;
}

function levels(now) {
  const own = now < LEVELS[0][0] ? [[now, now < 1 ? say("Nothing") : say("Only sees the page")]] : [];
  return [...own, ...LEVELS].map(([level, text], at, all) =>
    ({ text, value: level, isChosen: now >= level && now < (all[at + 1]?.[0] ?? Infinity) }));
}

const userNamed = (wanted) => settings.users.list.find(({ name }) => name === wanted);

// Without somebody who may do everything, nobody has to log in.
function confirmedForAll(name, question, yes, act, asksAlways) {
  const isLast = settings.users.list.every((user) => (user.level >= 100) === (user.name === name));
  const warning = say("Then everybody can change everything without logging in.");
  if (isLast) confirmed(`${question} ${warning}`, yes, act);
  else if (asksAlways) confirmed(question, yes, act);
  else act();
}

function userRows(users) {
  if (!users.length) return [];
  const rows = users.map(({ name, level }) => {
    const rights = choice(say("What {name} may use", { name }), levels(level), (next) => {
      const act = () => send("QLC+AUTH", "SET_USER_LEVEL", name, next);
      if (next >= 100) act();
      else confirmedForAll(name, say("Change what {name} may use?", { name }), say("Change"), act, false);
    });
    const password = make("input", {
      type: "password", ariaLabel: say("New password for {name}", { name }), placeholder: say("New password"), autocomplete: "new-password",
    });
    const change = (event) => {
      event.preventDefault();
      if (!password.value) return;
      if (password.value.includes("|")) return tell(say("Passwords cannot contain |."), 6);
      // Somebody else may have changed the user since.
      const user = userNamed(name);
      if (!user) return tell(say("{name} does not exist any more.", { name }), 6);
      send("QLC+AUTH", "ADD_USER", name, password.value, user.level);
      password.value = "";
    };
    const form = make("form", { onsubmit: change }, password, make("button", { textContent: say("Change") }));
    const remove = make("button", {
      textContent: say("Delete"), ariaLabel: say("Delete {name}", { name }),
      onclick: () => confirmedForAll(name, say("Delete the user {name}?", { name }), say("Delete"), () => send("QLC+AUTH", "DEL_USER", name), true),
    });
    return make("tr", { data: { key: name } }, make("td", { className: "name", textContent: name }), make("td", { data: { title: say("May use") } }, rights), make("td", { data: { title: say("Password") } }, form), make("td", {}, remove));
  });
  return [titled(say("Name"), say("May use"), say("Password"), ""), make("tbody", {}, ...rows)];
}

let added;
$("new-level").append(...LEVELS.map(([level, text]) => make("option", { textContent: text, value: level })));
$("add").onsubmit = (event) => {
  event.preventDefault();
  const [name, password] = [$("new-name").value.trim(), $("new-password").value];
  if (`${name}${password}`.includes("|")) return tell(say("Names and passwords cannot contain |."), 6);
  if (name.includes(":")) return tell(say("Names cannot contain a colon."), 6);
  if (userNamed(name)) return tell(say("{name} exists already.", { name }), 6);
  added = name;
  send("QLC+AUTH", "ADD_USER", name, password, $("new-level").value);
};

connect();
