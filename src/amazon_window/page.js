// The words and pictures of the page as shown, for `return_page::Page`. It runs once, when
// "Use this return" is pressed, and changes nothing on the page. Text boxes are not read.
(() => {
  const box = (rect) => ({ x: rect.x, y: rect.y, w: rect.width, h: rect.height });
  const shown = (rect) =>
    rect.width > 4 && rect.height > 4 && rect.bottom > 0 && rect.right > 0 &&
    rect.top < innerHeight && rect.left < innerWidth;
  const tidy = (text) => (text || "").replace(/\s+/g, " ").trim().slice(0, 400);
  // Every piece of text, joined per paragraph: the closest element that is not inline.
  const paragraphs = new Map();
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walker.nextNode() && paragraphs.size < 5000) {
    const node = walker.currentNode;
    if (!node.data.trim() || node.parentElement.closest("script,style,noscript,template,textarea,select")) continue;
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
      pictures.push({ ...box(rect), text, product: (image.currentSrc || image.src).includes("/images/I/") });
    } else {
      others.push(text);
    }
  }
  for (const element of document.querySelectorAll("a[title],span[title]")) others.push(tidy(element.title));
  return JSON.stringify({
    width: innerWidth,
    height: innerHeight,
    texts,
    pictures,
    others: others.filter((text) => text.length > 8),
  });
})()
