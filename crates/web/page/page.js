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

function tell(text, seconds) {
  clearTimeout(alertTimer);
  $("words").textContent = text;
  $("notice").hidden = !text;
  if (seconds) alertTimer = setTimeout(() => tell(""), seconds * 1000);
}

// What an alert said is over, but not that the connection is lost.
const untell = () => isConnected() && tell("");

function setLost(isLost) {
  document.body.classList.toggle("lost", isLost);
  document.querySelectorAll("main").forEach((main) => (main.inert = isLost));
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
    tell("No connection to QLCrs. Trying again.");
    setLost(true);
    setTimeout(connect, 1000);
  };
  own.onopen = () => {
    tell("");
    send("QLCRS", "SHOW");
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
  if (parts[0] === "ALERT") return tell(text.slice(6), 6);
  if (parts[0] === "QLCRS") {
    if (parts[1] === "SHOW") drawWhenFree(JSON.parse(text.slice(11)));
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
  document.querySelectorAll("nav a").forEach((link) => {
    link.hidden = link.dataset.tab !== "console" && !show.mayDesk;
  });
  drawConsole();
  drawUniverses();
}

// Tabs

const tab = { "/simpleDesk": "desk", "/keypad": "keypad" }[location.pathname] ?? "console";
$(tab).hidden = false;
document.querySelector(`[data-tab=${tab}]`).setAttribute("aria-current", "page");

// Load a project

$("load").onclick = () => $("file").click();
$("file").onchange = () => {
  const [file] = $("file").files;
  if (!file) return;
  $("file").value = "";
  $("question").textContent = `Open ${file.name}? It replaces the show that is running, for everybody.`;
  $("ask").returnValue = "";
  $("ask").onclose = () => $("ask").returnValue === "open" && open(file);
  $("ask").showModal();
};

async function open(file) {
  const form = new FormData();
  form.append("project", file);
  tell(`Opening ${file.name}`);
  try {
    const answer = await fetch("/loadProject", { method: "POST", body: form });
    if (answer.ok) untell();
    else tell(await answer.text(), 10);
  } catch {
    tell("The project was not sent.", 10);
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
    this.element.append(make("span", { textContent: "Not in the browser" }));
  }

  pad() {
    this.dial();
  }

  button({ icon }) {
    const { element } = this;
    element.classList.add("centre");
    element.tabIndex = 0;
    element.setAttribute("role", "button");
    if (!this.face.caption) element.ariaLabel = `Button ${this.id}`;
    if (icon) element.append(this.picture("icon"));
    element.append(make("span", { textContent: this.face.caption }));
    let down = false;
    const press = () => {
      if (!down) this.send(255);
      down = true;
      held.add(element);
    };
    const release = () => {
      if (down) this.send(0);
      down = false;
      letGo(element);
    };
    element.onpointerdown = (event) => {
      if (event.button) return;
      element.setPointerCapture(event.pointerId);
      press();
    };
    element.onpointerup = element.onpointercancel = element.onblur = release;
    element.onkeydown = (event) => {
      if (event.key !== " " && event.key !== "Enter") return;
      event.preventDefault();
      if (!event.repeat) press();
    };
    element.onkeyup = release;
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
    const title = face.caption || `Slider ${this.id}`;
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
      element.ariaLabel = this.face.caption || "Clock";
      element.title = "Click to start or pause, right-click to reset";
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
    const button = make("button", { textContent: this.face.caption || "Audio Triggers" });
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
    const turn = make("button", { textContent: "Off", title: "Enable or disable this frame" });
    const name = () => {
      const page = pages?.[this.page];
      const parts = [face.caption, pages && (page || `Page ${this.page + 1}`)];
      title.textContent = parts.filter(Boolean).join(" - ");
      turn.textContent = face.own.enabled ? "On" : "Off";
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
        arrow.ariaLabel = now ? "Expand" : "Collapse";
      };
      show_fold(folded.get(id) ?? collapsed);
      turn.onclick = () => this.send("FRAME_DISABLE", face.own.enabled ? 0 : 1);
      const page = (text, label, command) =>
        make("button", { className: "turn", textContent: text, ariaLabel: label, onclick: () => this.send(command) });
      element.append(make("div", { className: header ? "head" : "head folded" },
        arrow, title, enableButton ? turn : null,
        pages && page("‹", "Previous page", "PREV_PG"), pages && page("›", "Next page", "NEXT_PG")));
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
        note.title = "Double-click to write a note";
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
    const titles = ["#", "Name", "Fade In", "Fade Out", "Duration", "Notes"];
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
    const play = button("Play", "PLAY");
    const stop = button("Stop", "STOP");
    const back = button("Previous cue", "PREV");
    const next = button("Next cue", "NEXT");
    [back.textContent, next.textContent] = ["⏮︎", "⏭︎"];
    const signs = { play: ["Play", "▶︎"], pause: ["Pause", "⏸︎"], stop: ["Stop", "⏹︎"] };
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
    const fader = top && slider(0, 0, top, "Side fader", (value) => this.send("CUE_SIDECHANGE", value));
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
    const input = make("input", { value: old, ariaLabel: "Note" });
    const end = (text) => {
      input.onblur = null;
      cell.textContent = text;
      if (text !== old) this.send("CUE_STEP_NOTE", at, text);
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
      const picker = make("input", { type: "color", ariaLabel: `Colour ${at + 1}` });
      picker.oninput = () =>
        this.send("MATRIX_COLOR_CHANGE", `COLOR_${at + 1}`, parseInt(picker.value.slice(1), 16));
      // It only follows others without the focus.
      picker.onchange = () => picker.blur();
      return [at + 1, picker];
    }));
    if (pickers.size) rest.append(make("div", { className: "row" }, ...pickers.values()));
    const choice = patterns && make("select", { ariaLabel: "Pattern" },
      ...show.patterns.map((name) => make("option", { textContent: name })));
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
      const button = make("button", { textContent: control.text ?? "", onclick: () => this.send("MATRIX_PUSHBUTTON", number) });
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
  const track = slider(0, 0, 255, `Channel ${number}`, (value) => {
    output.textContent = value;
    send("CH", channel(number), value);
  });
  faders.set(number, follower(track, (value) => (output.textContent = track.input.value = value)));
  const [group, colour] = kind.split(".");
  const mark = make("div", { className: "kind", textContent: kind && !colour?.replace("#000000", "") ? KINDS[group] ?? "" : "" });
  if (colour && colour !== "#000000") mark.style.background = colour;
  const reset = make("button", {
    textContent: "×", ariaLabel: `Reset channel ${number}`,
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
  key("Clear", () => (line.value = ""), "half"),
  key("Reset channels", resetChannels, "half"),
  key("Reset universe 1", () => send("QLC+API", "sdResetUniverse", 1), "apart"),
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
    return tell("Type for example 1 THRU 10 AT 255, or 5 AT +10.", 6);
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
  if (!channels.length) return tell("Type the channel to reset, for example 1 THRU 10.", 6);
  line.value = "";
  channels.forEach((number) => send("QLC+API", "sdResetChannel", number));
}

connect();
