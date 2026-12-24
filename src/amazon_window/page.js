// Finds the return on the open page for `return_page::Page`: the body of an async function,
// run when "Use this return" is pressed. It scrolls through the page and the panels in it, so
// that parts loaded late are there too, and brings the next picture that can be the QR code into
// view. `before` is null, or the `state` it gave last time to go on with the picture after that
// one: WebKitGTK keeps no variables between runs. What is typed on the page is not read.
const wait = (time) => new Promise((done) => setTimeout(done, time));
const move = (element, top) => element.scrollTo({ top, behavior: "instant" });
const root = document.scrollingElement || document.documentElement;
const inView = (rect) =>
  rect.top >= 0 && rect.left >= 0 && rect.bottom <= innerHeight && rect.right <= innerWidth;
const isPhoto = (element) => (element.currentSrc || element.src || "").includes("/images/I/");

let state = before;
if (!state) {
  const panels = [...document.querySelectorAll("body *")]
    .filter((e) => e.clientHeight > 80 && e.scrollHeight > e.clientHeight + 20)
    .filter((e) => /auto|scroll/.test(getComputedStyle(e).overflowY))
    .slice(0, 10);
  const places = [root, ...panels].map((element) => [element, element.scrollTop]);
  const end = Date.now() + 5000;
  for (const [element, start] of places) {
    const step = Math.max(80, (element === root ? innerHeight : element.clientHeight) * 0.8);
    // The height is asked for each time, as a page can grow while it loads.
    for (let top = 0; top < element.scrollHeight && Date.now() < end; top += step) {
      move(element, top);
      await wait(80);
    }
    move(element, start);
  }
  const loaded = Date.now() + 1500;
  while (Date.now() < loaded && [...document.images].some((i) => !i.complete && i.loading !== "lazy")) {
    await wait(100);
  }
  // Pictures that can be the code, the likeliest first. What the person has in view wins.
  const score = (element) => {
    const rect = element.getBoundingClientRect();
    const about = [element, element.parentElement]
      .map((e) => `${e.id} ${e.getAttribute("class")} ${e.getAttribute("alt")} ${e.getAttribute("aria-label")}`)
      .join(" ");
    return (
      (inView(rect) ? 4 : 0) +
      (/qr|barcode/i.test(about) || /qr|barcode/i.test((element.src || "").slice(0, 300)) ? 2 : 0) +
      (element.tagName === "CANVAS" || (element.src || "").startsWith("data:") ? 1 : 0) -
      (element.tagName === "IFRAME" ? 1 : 0)
    );
  };
  const codes = [...document.querySelectorAll("img,canvas,svg,iframe")]
    .filter((element) => {
      const { width, height } = element.getBoundingClientRect();
      const square = Math.abs(width - height) <= 0.15 * Math.max(width, height);
      return width >= 60 && height >= 60 && !isPhoto(element) && (square || element.tagName === "IFRAME");
    })
    .map((element) => [score(element), element])
    .sort((a, b) => b[0] - a[0])
    .slice(0, 6)
    .map(([, element]) => element);
  const all = [...document.querySelectorAll("*")];
  state = {
    places: places.map(([element, top]) => [all.indexOf(element), top]),
    codes: codes.map((element) => all.indexOf(element)),
  };
}

const now = [...document.querySelectorAll("*")];
const code = now[state.codes.shift()];
if (code) {
  if (!inView(code.getBoundingClientRect())) {
    code.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
  }
} else {
  for (const [index, top] of state.places) if (now[index]) move(now[index], top);
}
await wait(150);

const box = (rect) => ({ x: rect.x, y: rect.y, w: rect.width, h: rect.height });
// Hidden text is often moved off to the left or made one dot large.
const shown = (rect) =>
  rect.width > 4 && rect.height > 4 && rect.right + scrollX > 0 && rect.bottom + scrollY > 0;
const tidy = (text) => (text || "").replace(/\s+/g, " ").trim().slice(0, 400);
// Every piece of text, joined per paragraph: the closest element that is not inline.
const paragraphs = new Map();
const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
while (walker.nextNode() && paragraphs.size < 5000) {
  const node = walker.currentNode;
  if (!node.data.trim() || node.parentElement.closest("script,style,noscript,template,textarea,select")) {
    continue;
  }
  let element = node.parentElement;
  while (element.parentElement && getComputedStyle(element).display === "inline") {
    element = element.parentElement;
  }
  paragraphs.set(element, (paragraphs.get(element) || "") + node.data);
}
const texts = [];
// Whole names are often on the page but hidden, with a shortened one shown.
const others = [];
for (const [element, text] of paragraphs) {
  const rect = element.getBoundingClientRect();
  if (shown(rect) && getComputedStyle(element).visibility === "visible") {
    texts.push({ ...box(rect), text: tidy(text) });
  } else {
    others.push(tidy(text));
  }
}
const pictures = [];
for (const image of document.images) {
  const rect = image.getBoundingClientRect();
  const text = tidy(image.alt);
  if (shown(rect)) {
    // Amazon keeps product photos in this folder, and icons in others.
    pictures.push({ ...box(rect), text, product: isPhoto(image) });
  } else {
    others.push(text);
  }
}
for (const element of document.querySelectorAll("a[title],span[title]")) others.push(tidy(element.title));
const more = !!code;
return JSON.stringify({
  width: innerWidth,
  height: innerHeight,
  more,
  state,
  texts,
  pictures,
  others: others.filter((text) => text.length > 8),
});
