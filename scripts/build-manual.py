#!/usr/bin/env python3
"""Build the ThermalPrint user manual (static HTML) from docs/manual/pages.

The page layout, stylesheet, and search script are the same as the Voltkit and Battery
Health Center manuals, so the three read as one family. Standard library only, and
compatible with Python 3.8 and newer (the APT release job runs Python 3.10).

The English pages live in docs/manual/pages and are published at the manual root. The
translations live in a folder named for their language (pages/es, pages/de, pages/fr,
pages/pt, pages/it) and are published into the same folder name, so a page keeps its file
name in every language. The app opens the folder that matches its interface language.

Each page is an HTML fragment that starts with a comment holding `title`, `group`, and
`summary`; pages are ordered by filename. `group` is the English group key listed in
GROUP_ORDER. Shortcodes:

    {{figure:name|Alt text|Caption}}   a screenshot that follows the reader's light or dark
                                       theme (img/name-light.webp and img/name-dark.webp)
    {{image:name|Alt text|Caption}}    one picture for both themes (img/name.webp)
    {{pages-table}}                    a table of every page with its summary

The build fails on broken links, missing images, images without alt text, or a translation
that is missing a page.
"""
import argparse
import html
import json
from pathlib import Path
import re
import shutil
import sys
import unicodedata

ROOT = Path(__file__).resolve().parent.parent
MANUAL = ROOT / "docs" / "manual"
REPOSITORY = "https://github.com/arios4k/thermalprint"
AUTHOR = "https://github.com/arios4k"
SITE_URL = "https://arios4k.github.io/thermalprint/manual/"
GROUP_ORDER = ["Start here", "The app", "Settings and data", "Reference"]

# code, folder (empty for English), label in its own language, html lang attribute.
LANGUAGES = [
    ("en", "", "English", "en"),
    ("es", "es", "Español", "es"),
    ("de", "de", "Deutsch", "de"),
    ("fr", "fr", "Français", "fr"),
    ("pt", "pt", "Português", "pt-BR"),
    ("it", "it", "Italiano", "it"),
    ("id", "id", "Bahasa Indonesia", "id"),
]

CHROME = {
    "en": dict(
        site="ThermalPrint Manual",
        menu="Open the menu",
        close="Close the menu",
        search="Search the manual…",
        search_aria="Search the manual",
        nav="Manual pages",
        toc="On this page",
        prev="Previous",
        next="Next",
        by="By",
        anchor="Link to this section",
        page_col="Page",
        covers_col="What it covers",
        langs="Language",
        no_match="No page matches “{query}”.",
        groups={
            "Start here": "Start here",
            "The app": "The app",
            "Settings and data": "Settings and data",
            "Reference": "Reference",
        },
        footer='Written by Alexis Rios-Negron · ThermalPrint {version} · '
        '<a href="{repo}/issues">Report a problem with this manual</a> · MIT License',
    ),
    "es": dict(
        site="Manual de ThermalPrint",
        menu="Abrir el menú",
        close="Cerrar el menú",
        search="Buscar en el manual…",
        search_aria="Buscar en el manual",
        nav="Páginas del manual",
        toc="En esta página",
        prev="Anterior",
        next="Siguiente",
        by="Por",
        anchor="Enlace a esta sección",
        page_col="Página",
        covers_col="Qué explica",
        langs="Idioma",
        no_match="Ninguna página coincide con «{query}».",
        groups={
            "Start here": "Empieza aquí",
            "The app": "La aplicación",
            "Settings and data": "Ajustes y datos",
            "Reference": "Referencia",
        },
        footer='Escrito por Alexis Rios-Negron · ThermalPrint {version} · '
        '<a href="{repo}/issues">Informa de un problema con este manual</a> · Licencia MIT',
    ),
    "de": dict(
        site="ThermalPrint-Handbuch",
        menu="Menü öffnen",
        close="Menü schließen",
        search="Handbuch durchsuchen…",
        search_aria="Handbuch durchsuchen",
        nav="Handbuchseiten",
        toc="Auf dieser Seite",
        prev="Zurück",
        next="Weiter",
        by="Von",
        anchor="Link zu diesem Abschnitt",
        page_col="Seite",
        covers_col="Inhalt",
        langs="Sprache",
        no_match="Keine Seite passt zu „{query}“.",
        groups={
            "Start here": "Erste Schritte",
            "The app": "Die App",
            "Settings and data": "Einstellungen und Daten",
            "Reference": "Nachschlagewerk",
        },
        footer='Geschrieben von Alexis Rios-Negron · ThermalPrint {version} · '
        '<a href="{repo}/issues">Ein Problem mit diesem Handbuch melden</a> · MIT-Lizenz',
    ),
    "fr": dict(
        site="Manuel de ThermalPrint",
        menu="Ouvrir le menu",
        close="Fermer le menu",
        search="Rechercher dans le manuel…",
        search_aria="Rechercher dans le manuel",
        nav="Pages du manuel",
        toc="Sur cette page",
        prev="Précédent",
        next="Suivant",
        by="Par",
        anchor="Lien vers cette section",
        page_col="Page",
        covers_col="Contenu",
        langs="Langue",
        no_match="Aucune page ne correspond à « {query} ».",
        groups={
            "Start here": "Pour commencer",
            "The app": "L’application",
            "Settings and data": "Réglages et données",
            "Reference": "Référence",
        },
        footer='Écrit par Alexis Rios-Negron · ThermalPrint {version} · '
        '<a href="{repo}/issues">Signaler un problème dans ce manuel</a> · Licence MIT',
    ),
    "pt": dict(
        site="Manual do ThermalPrint",
        menu="Abrir o menu",
        close="Fechar o menu",
        search="Pesquisar no manual…",
        search_aria="Pesquisar no manual",
        nav="Páginas do manual",
        toc="Nesta página",
        prev="Anterior",
        next="Próxima",
        by="Por",
        anchor="Link para esta seção",
        page_col="Página",
        covers_col="O que explica",
        langs="Idioma",
        no_match="Nenhuma página corresponde a “{query}”.",
        groups={
            "Start here": "Comece aqui",
            "The app": "O aplicativo",
            "Settings and data": "Ajustes e dados",
            "Reference": "Referência",
        },
        footer='Escrito por Alexis Rios-Negron · ThermalPrint {version} · '
        '<a href="{repo}/issues">Informar um problema neste manual</a> · Licença MIT',
    ),
    "it": dict(
        site="Manuale di ThermalPrint",
        menu="Apri il menu",
        close="Chiudi il menu",
        search="Cerca nel manuale…",
        search_aria="Cerca nel manuale",
        nav="Pagine del manuale",
        toc="In questa pagina",
        prev="Precedente",
        next="Successiva",
        by="Di",
        anchor="Link a questa sezione",
        page_col="Pagina",
        covers_col="Cosa spiega",
        langs="Lingua",
        no_match="Nessuna pagina corrisponde a “{query}”.",
        groups={
            "Start here": "Per iniziare",
            "The app": "L’app",
            "Settings and data": "Impostazioni e dati",
            "Reference": "Riferimento",
        },
        footer='Scritto da Alexis Rios-Negron · ThermalPrint {version} · '
        '<a href="{repo}/issues">Segnala un problema in questo manuale</a> · Licenza MIT',
    ),    "id": dict(
        site="Manual ThermalPrint",
        menu="Buka menu",
        close="Tutup menu",
        search="Cari di manual…",
        search_aria="Cari di manual",
        nav="Halaman manual",
        toc="Di halaman ini",
        prev="Sebelumnya",
        next="Berikutnya",
        by="Oleh",
        anchor="Tautan ke bagian ini",
        page_col="Halaman",
        covers_col="Isi penjelasan",
        langs="Bahasa",
        no_match="Tidak ada halaman yang cocok dengan “{query}”.",
        groups={
            "Start here": "Mulai di sini",
            "The app": "Aplikasi",
            "Settings and data": "Pengaturan dan data",
            "Reference": "Referensi",
        },
        footer='Ditulis oleh Alexis Rios-Negron · ThermalPrint {version} · '
        '<a href="{repo}/issues">Laporkan masalah di manual ini</a> · Lisensi MIT',
    ),
}

PAGE = """<!doctype html>
<html lang="@LANG@"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>@TITLE@</title>
<meta name="description" content="@DESC@">
<meta name="author" content="Alexis Rios-Negron">
<link rel="icon" href="@P@img/icon.svg"><link rel="stylesheet" href="@P@style.css">@ALTERNATES@</head>
<body>
<header class="top"><button class="menu" aria-label="@MENU@" aria-expanded="false" aria-controls="nav">☰</button>
<a class="brand" href="@P@index.html"><img src="@P@img/icon.svg" alt="" width="28" height="28"> <span>@SITE@</span></a>
<button class="find" aria-label="@SEARCH_ARIA@" aria-expanded="false">⌕</button>
<input id="q" type="search" placeholder="@SEARCH@" aria-label="@SEARCH_ARIA@" autocomplete="off">
<a class="ghost" href="@REPO@">GitHub</a>
<nav class="langs" aria-label="@LANGS_ARIA@">@LANGS@</nav></header>
<div id="results" class="results" hidden></div>
<div class="layout">
<aside class="side" id="nav" aria-label="@NAV@"><div class="drawer-head"><a class="brand" href="@P@index.html"><img src="@P@img/icon.svg" alt="" width="28" height="28"> <span>@SITE@</span></a><button class="close" aria-label="@CLOSE@">✕ @CLOSE@</button></div>@SIDENAV@</aside>
<main><details class="toc-m"><summary>@TOC@</summary><ul>@TOCLIST@</ul></details><article>@BODY@</article>@PAGER@
<footer>@FOOTER@</footer></main>
<aside class="toc" aria-label="@TOC@"><div class="group-title">@TOC@</div><ul>@TOCLIST@</ul></aside>
</div><script src="@P@manual.js" data-search="search.json" data-empty="@NO_MATCH@"></script></body></html>
"""


class ManualError(Exception):
    pass


def esc(text: str) -> str:
    return html.escape(text, quote=True)


def version() -> str:
    """The crate version. Read without tomllib so old Pythons (Ubuntu 22.04 has 3.10) work."""
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    package = re.search(r"^\[package\]\s*$(.*?)(?=^\[|\Z)", manifest, re.S | re.M)
    found = re.search(r'^version\s*=\s*"([^"]+)"', package.group(1) if package else "", re.M)
    if not found:
        raise ManualError("Cargo.toml has no [package] version")
    return found.group(1)


def slugify(text: str) -> str:
    text = re.sub(r"<[^>]+>", "", html.unescape(text))
    # Strip accents so a translated heading still gives a readable, ASCII id.
    text = "".join(c for c in unicodedata.normalize("NFKD", text) if not unicodedata.combining(c))
    text = text.lower()
    return re.sub(r"[^a-z0-9]+", "-", text).strip("-") or "section"


def page_folder(code: str) -> Path:
    folder = next(folder for candidate, folder, _, _ in LANGUAGES if candidate == code)
    return MANUAL / "pages" / folder if folder else MANUAL / "pages"


def parse_page(path: Path) -> dict:
    source = path.read_text(encoding="utf-8")
    match = re.match(r"\s*<!--(.*?)-->\s*", source, re.S)
    if not match:
        raise ManualError(f"{path.name}: missing metadata comment")
    meta = dict(
        (key.strip(), value.strip())
        for key, _, value in (line.partition(":") for line in match.group(1).strip().splitlines())
    )
    for key in ("title", "group", "summary"):
        if not meta.get(key):
            raise ManualError(f"{path.name}: metadata is missing '{key}'")
    if meta["group"] not in GROUP_ORDER:
        raise ManualError(f"{path.name}: unknown group {meta['group']!r}")
    stem = re.sub(r"^\d+-", "", path.stem)
    return {
        **meta,
        "slug": stem,
        "file": f"{stem}.html",
        "source": path,
        "body": source[match.end():],
    }


def load_pages(code: str) -> list:
    folder = page_folder(code)
    sources = sorted(folder.glob("*.html"))
    if not sources:
        raise ManualError(f"No pages found in {folder.relative_to(ROOT)}")
    parsed = [parse_page(p) for p in sources]
    order = {p["file"]: n for n, p in enumerate(parsed)}
    return sorted(parsed, key=lambda p: (GROUP_ORDER.index(p["group"]), order[p["file"]]))


def expand_shortcodes(body: str, images: set, page: str, pages: list, chrome: dict, prefix: str) -> str:
    def parts(raw):
        name, alt, caption = (part.strip() for part in raw.split("|", 2))
        if not alt:
            raise ManualError(f"{page}: image {name!r} needs alt text")
        return name, alt, caption

    def themed(match):
        name, alt, caption = parts(match.group(1))
        for theme in ("light", "dark"):
            if f"{name}-{theme}" not in images:
                raise ManualError(f"{page}: missing image img/{name}-{theme}.webp")
        return (
            "<figure><picture>"
            f'<source media="(prefers-color-scheme: dark)" srcset="{prefix}img/{name}-dark.webp">'
            f'<img src="{prefix}img/{name}-light.webp" alt="{esc(alt)}" loading="lazy">'
            f"</picture><figcaption>{caption}</figcaption></figure>"
        )

    def single(match):
        name, alt, caption = parts(match.group(1))
        if name not in images:
            raise ManualError(f"{page}: missing image img/{name}.webp")
        return (
            f'<figure><img src="{prefix}img/{name}.webp" alt="{esc(alt)}" loading="lazy">'
            f"<figcaption>{caption}</figcaption></figure>"
        )

    def table(_):
        rows = "".join(
            f'<tr><td><a href="{p["file"]}">{esc(p["title"])}</a></td><td>{esc(p["summary"])}</td></tr>'
            for p in pages
            if p["slug"] != "index"
        )
        return (
            '<div class="table"><table><thead><tr>'
            f"<th>{esc(chrome['page_col'])}</th><th>{esc(chrome['covers_col'])}</th>"
            f"</tr></thead><tbody>{rows}</tbody></table></div>"
        )

    body = re.sub(r"\{\{figure:(.*?)\}\}", themed, body)
    body = re.sub(r"\{\{image:(.*?)\}\}", single, body)
    return re.sub(r"\{\{pages-table\}\}", table, body)


def convert(body: str, anchor_label: str, ids: list = None):
    """Give headings ids and anchors, wrap tables, and return (html, headings).

    A translation passes the English page's ids so #section links keep working in
    every language, instead of naming anchors after translated headings.
    """
    body = re.sub(r"<table\b", '<div class="table"><table', body)
    body = body.replace("</table>", "</table></div>")
    # Tables written by the pages-table shortcode are already wrapped.
    body = body.replace('<div class="table"><div class="table">', '<div class="table">').replace("</table></div></div>", "</table></div>")
    heads, seen = [], set()
    supplied = list(ids or [])
    position = 0

    def heading(match):
        nonlocal position
        level, attrs, text = match.group(1), match.group(2), match.group(3)
        found = re.search(r'id="([^"]+)"', attrs)
        # Consume the English id for every h2/h3 so explicit and generated ids stay aligned.
        # The generated h1 is not in the list.
        candidate = None
        if level in "23":
            if position < len(supplied):
                candidate = supplied[position]
            position += 1
        ident = found.group(1) if found else (candidate or slugify(text))
        while ident in seen:
            ident += "-2"
        seen.add(ident)
        if level in "23":
            heads.append((int(level), ident, re.sub(r"<[^>]+>", "", text)))
        anchor = (
            f'<a class="anchor" href="#{ident}" aria-label="{esc(anchor_label)}">#</a>'
            if level != "1"
            else ""
        )
        return f'<h{level} id="{ident}">{text}{anchor}</h{level}>'

    return re.sub(r"<h([1-3])([^>]*)>(.*?)</h\1>", heading, body, flags=re.S), heads


def language_links(prefix: str, file: str, active: str) -> str:
    """The switcher on every page, pointing at the same page in each language."""
    links = []
    for code, folder, label, _ in LANGUAGES:
        href = prefix + (f"{folder}/{file}" if folder else file)
        current = ' aria-current="true"' if code == active else ""
        links.append(f'<a href="{esc(href)}" lang="{code}" hreflang="{code}"{current}>{esc(label)}</a>')
    return "".join(links)


def alternates(file: str) -> str:
    links = []
    for code, folder, _, html_lang in LANGUAGES:
        href = SITE_URL + (f"{folder}/{file}" if folder else file)
        links.append(f'<link rel="alternate" hreflang="{html_lang}" href="{href}">')
    return "".join(links)


def build_language(output: Path, code: str, images: set, current: str, english_ids: dict) -> list:
    folder = next(folder for candidate, folder, _, _ in LANGUAGES if candidate == code)
    html_lang = next(lang for candidate, _, _, lang in LANGUAGES if candidate == code)
    chrome = CHROME[code]
    # Language pages live one folder deep, so their links start at the site root.
    prefix = "../" if folder else ""
    destination = output / folder
    destination.mkdir(parents=True, exist_ok=True)

    pages = load_pages(code)
    for page in pages:
        body = expand_shortcodes(page["body"], images, page["file"], pages, chrome, prefix)
        page["body"], page["heads"] = convert(
            f"<h1>{esc(page['title'])}</h1>" + body,
            chrome["anchor"],
            english_ids.get(page["file"]),
        )
        plain = re.sub(r'<a class="anchor"[^>]*>#</a>', "", page["body"])
        page["text"] = re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", " ", plain))).strip()

    def nav(active):
        out = ""
        for group in GROUP_ORDER:
            members = [p for p in pages if p["group"] == group]
            if not members:
                continue
            out += f'<div class="group"><div class="group-title">{esc(chrome["groups"][group])}</div><ul>'
            for p in members:
                cur = ' aria-current="page"' if p["slug"] == active else ""
                out += f'<li><a href="{p["file"]}"{cur}>{esc(p["title"])}</a></li>'
            out += "</ul></div>"
        return out

    (destination / "search.json").write_text(
        json.dumps(
            [
                dict(
                    url=p["file"],
                    title=p["title"],
                    group=chrome["groups"][p["group"]],
                    text=p["text"][:6000],
                    heads=[dict(id=i, t=t) for _, i, t in p["heads"]],
                )
                for p in pages
            ],
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )

    byline = (
        f'<p class="byline">{esc(chrome["by"])} '
        f'<a href="{AUTHOR}">Alexis Rios-Negron</a> · ThermalPrint {current}</p>'
    )
    footer = chrome["footer"].format(version=current, repo=REPOSITORY)
    for number, page in enumerate(pages):
        toc = "".join(
            f'<li class="l{level}"><a href="#{ident}">{esc(text)}</a></li>'
            for level, ident, text in page["heads"]
        )
        previous = pages[number - 1] if number else None
        following = pages[number + 1] if number + 1 < len(pages) else None
        pager = '<nav class="pager" aria-label="Previous and next page">'
        pager += (
            f'<a class="prev" href="{previous["file"]}"><span>{esc(chrome["prev"])}</span>{esc(previous["title"])}</a>'
            if previous
            else "<span></span>"
        )
        pager += (
            f'<a class="next" href="{following["file"]}"><span>{esc(chrome["next"])}</span>{esc(following["title"])}</a>'
            if following
            else "<span></span>"
        )
        pager += "</nav>"
        title = chrome["site"] if page["title"] == chrome["site"] else f"{page['title']} · {chrome['site']}"
        text = PAGE
        for key, value in {
            "@LANG@": html_lang,
            "@TITLE@": esc(title),
            "@SITE@": esc(chrome["site"]),
            "@DESC@": esc(page["summary"]),
            "@MENU@": esc(chrome["menu"]),
            "@CLOSE@": esc(chrome["close"]),
            "@SEARCH@": esc(chrome["search"]),
            "@SEARCH_ARIA@": esc(chrome["search_aria"]),
            "@NAV@": esc(chrome["nav"]),
            "@TOC@": esc(chrome["toc"]),
            "@LANGS_ARIA@": esc(chrome["langs"]),
            "@LANGS@": language_links(prefix, page["file"], code),
            "@ALTERNATES@": alternates(page["file"]),
            "@REPO@": REPOSITORY,
            "@SIDENAV@": nav(page["slug"]),
            "@TOCLIST@": toc,
            "@PAGER@": pager,
            "@FOOTER@": footer,
            "@NO_MATCH@": esc(chrome["no_match"]),
            "@P@": prefix,
        }.items():
            text = text.replace(key, value)
        body = page["body"].replace("</h1>", "</h1>" + byline, 1)
        (destination / page["file"]).write_text(text.replace("@BODY@", body), encoding="utf-8")
    return pages


def check(output: Path, sites: list) -> None:
    """A broken link, missing image, or image without alt text fails the build."""
    ids = {}
    for destination, pages in sites:
        for page in pages:
            ids[(destination / page["file"]).resolve()] = set(
                re.findall(r'id="([^"]+)"', (destination / page["file"]).read_text(encoding="utf-8"))
            )
    bad = []
    for destination, pages in sites:
        for page in pages:
            where = (destination / page["file"]).resolve()
            text = where.read_text(encoding="utf-8")
            for href in re.findall(r'href="([^"]+)"', text):
                if re.match(r"(https?:|mailto:|data:|#)", href):
                    continue
                target, _, fragment = href.partition("#")
                target = target or page["file"]
                resolved = (where.parent / target).resolve()
                if resolved in ids:
                    if fragment and fragment not in ids[resolved]:
                        bad.append(f"{where.name}: no section {href}")
                elif not resolved.exists():
                    bad.append(f"{where.name}: no page {href}")
            for source in re.findall(r'(?:src|srcset)="([^"]+)"', text):
                if not (where.parent / source).exists():
                    bad.append(f"{where.name}: missing {source}")
            for tag in re.findall(r"<img\b[^>]*>", text):
                if 'alt="' not in tag:
                    bad.append(f"{where.name}: image without alt text: {tag[:70]}")
    if bad:
        raise ManualError("Broken links or images in the manual:\n  " + "\n  ".join(bad))


def build(output: Path) -> list:
    english = load_pages("en")
    expected = [p["file"] for p in english]
    for code, folder, _, _ in LANGUAGES[1:]:
        pages = load_pages(code)
        if [p["file"] for p in pages] != expected:
            raise ManualError(
                f"{folder}: translation must have the same {len(expected)} pages as English"
            )
    images = {p.stem for p in (MANUAL / "img").glob("*.webp")}
    current = version()

    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    shutil.copytree(MANUAL / "img", output / "img")
    for name in ("style.css", "manual.js"):
        shutil.copy2(MANUAL / name, output / name)

    sites = []
    english_ids = {}
    for code, folder, _, _ in LANGUAGES:
        pages = build_language(output, code, images, current, english_ids)
        if code == "en":
            english_ids = {p["file"]: [ident for _, ident, _ in p["heads"]] for p in pages}
        sites.append((output / folder, pages))
    (output / ".nojekyll").touch()
    check(output, sites)
    return english


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, default=ROOT / "target" / "manual")
    args = parser.parse_args()
    try:
        pages = build(args.output)
    except ManualError as error:
        print(f"Manual build failed: {error}", file=sys.stderr)
        return 1
    print(f"Built {len(pages)} pages in {len(LANGUAGES)} languages into {args.output}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
