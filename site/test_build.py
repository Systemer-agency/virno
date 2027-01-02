#!/usr/bin/env python3
"""Tests of site/build.py: `make site-check`."""
import json
import re
import tempfile
import unittest
from pathlib import Path

import build

PAGE = "<!--\ntitle: {0}\ndescription: Про {0}\n-->\n<h1 id=\"zmist\">{0}</h1>{1}"


class Build(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.src, self.public = Path(tmp.name, "src"), Path(tmp.name, "public")
        for d in ("src/pages/blog", "public/css", "public/js", "public/img", "public/fonts"):
            Path(tmp.name, d).mkdir(parents=True)
        for f in ("css/site.css", "js/site.js", "js/chat.js", "js/demo.js", "js/pay.js", "img/favicon.svg", "img/favicon-32.png",
                  "img/apple-touch-icon-180.png", "fonts/Unbounded-cyrillic.woff2", "fonts/Onest-cyrillic.woff2"):
            (self.public / f).write_text("x")
        (self.src / "header.html").write_text('<a data-nav="blog" href="/blog/">Блог</a><a href="/login">Увійти</a>')
        (self.src / "footer.html").write_text('<a href="/support">Підтримка</a>')
        self.page("holovna")
        self.page("blog")

    def page(self, name, body=""):
        (self.src / "pages" / f"{name}.html").write_text(PAGE.format(name, body), "utf-8")

    def build(self):
        return build.build(self.src, self.public)

    def test_every_page_gets_its_own_address(self):
        self.page("blog/a")
        files = self.build()
        self.assertLessEqual({"index.html", "blog/index.html", "blog/a/index.html"}, set(files))
        self.assertIn(f'rel="canonical" href="{build.SITE}/blog/a/"', files["blog/a/index.html"])
        self.assertIn(f"<loc>{build.SITE}/blog/a/</loc>", files["sitemap.xml"])

    def test_the_menu_marks_the_section_of_the_page(self):
        self.page("blog/a")
        files = self.build()
        self.assertIn('data-nav="blog" aria-current="page"', files["blog/a/index.html"])
        self.assertNotIn("aria-current", files["index.html"])

    def test_the_installed_program_opens_at_the_login(self):
        manifest = json.loads(self.build()["manifest.json"])
        program = json.loads((build.HERE.parent / build.MANIFEST).read_text("utf-8"))
        self.assertEqual(manifest, {**program, "start_url": "/login"})

    def test_no_file_of_the_website_hides_a_file_of_the_program(self):
        web = build.HERE.parent / "engine/app/web"
        program = {f.relative_to(web).as_posix() for f in web.rglob("*") if f.is_file()}
        website = build.HERE / "public"
        both = {f.relative_to(website).as_posix() for f in website.rglob("*") if f.is_file()} & program
        self.assertLessEqual(both, {"index.html", "manifest.json"})
        # what the build of Flutter adds at the root, and the interface of the program
        reserved = {"assets", "canvaskit", "help", "health", "icons", "login", "rpc", "enter", "support"}
        self.assertFalse(reserved & {f.name for f in website.iterdir()})

    def test_the_missing_page_is_not_offered_to_search(self):
        self.page("404")
        files = self.build()
        self.assertIn("noindex", files["404.html"])
        self.assertNotIn("404", files["sitemap.xml"])

    def test_the_first_page_of_the_try_out_leads_back_to_the_website(self):
        self.page("demo")
        files = self.build()
        page = files["demo/index.html"]
        self.assertIn(f'href="{build.SITE}/blog/"', page)
        self.assertNotIn('href="/blog/"', page)
        self.assertIn('src="/js/demo.js?v=', page)
        self.assertIn("noindex", page)
        self.assertNotIn("demo", files["sitemap.xml"])
        self.assertNotIn("demo.js", files["index.html"])

    def test_the_chat_is_on_every_page_but_the_first_one_of_the_try_out(self):
        for name in ("404", "blog/a", "demo"):
            self.page(name)
        files = self.build()
        for name in ("index.html", "404.html", "blog/a/index.html"):
            self.assertIn('src="/js/chat.js?v=', files[name])
        self.assertNotIn("chat.js", files["demo/index.html"])

    def test_a_link_to_no_page_is_refused(self):
        self.page("blog", '<a href="/nema/">x</a>')
        with self.assertRaisesRegex(build.SiteError, "/nema/"):
            self.build()

    def test_a_link_to_no_place_of_a_page_is_refused(self):
        self.page("holovna", '<a href="/blog/#zmist">x</a>')
        self.build()
        self.page("holovna", '<a href="/blog/#nema">x</a>')
        with self.assertRaisesRegex(build.SiteError, "#nema"):
            self.build()

    def test_the_same_id_twice_is_refused(self):
        self.page("blog", '<p id="a"></p><p id="a"></p>')
        with self.assertRaisesRegex(build.SiteError, "twice"):
            self.build()

    def test_a_page_without_a_description_is_refused(self):
        (self.src / "pages/blog.html").write_text('<!--\ntitle: Блог\n-->\n<h1 id="a">x</h1>')
        with self.assertRaisesRegex(build.SiteError, "description"):
            self.build()

    def test_a_changed_script_gets_a_new_address(self):
        before = self.build()["index.html"]
        (self.public / "js/site.js").write_text("y")
        self.assertNotEqual(before, self.build()["index.html"])

    def test_a_new_film_gets_a_new_address(self):
        self.page("holovna", '<video poster="/img/f.webp"><source src="/img/f.webm"></video>')
        (self.public / "img/f.webp").write_text("x")
        with self.assertRaisesRegex(build.SiteError, "/img/f.webm"):
            self.build()
        (self.public / "img/f.webm").write_text("x")
        before = self.build()["index.html"]
        self.assertRegex(before, r'poster="/img/f\.webp\?v=\w{10}"><source src="/img/f\.webm\?v=\w{10}"')
        (self.public / "img/f.webm").write_text("y")
        self.assertNotEqual(before, self.build()["index.html"])


class Website(unittest.TestCase):
    """The pages as they are in site/public."""

    def test_no_picture_is_at_an_address_that_browsers_keep(self):
        for page in (Path(__file__).parent / "public").rglob("*.html"):
            self.assertEqual([], re.findall(r'"[^"\s]*/img/[^"?]+"', page.read_text("utf-8")), page)

    def test_the_demo_is_a_button_of_the_header_and_a_link_of_the_menu_and_the_footer(self):
        pages = sorted((Path(__file__).parent / "public").rglob("*.html"))
        self.assertTrue(pages)
        for page in pages:
            text = page.read_text("utf-8")
            with self.subTest(page=page.name):
                for part, times in (
                    (r"<header.*?</header>", 2),
                    (r'<nav aria-label="Меню">.*?</nav>', 1),
                    (r"<footer.*?</footer>", 1),
                ):
                    found = re.search(part, text, re.S)
                    self.assertEqual(len(re.findall(r'href="[^"]*/demo/"', found[0])), times)
                button = re.search(r"<header.*?(<a [^>]*v-demo[^>]*>)", text, re.S)[1]
                self.assertIn("v-btn", button)
                self.assertRegex(button, r'href="[^"]*/demo/"')

    def test_the_film_of_the_home_page_is_as_long_as_its_scenes(self):
        """Every scene of the window has its story and its button, and the height of the film fits them."""
        public = Path(__file__).parent / "public"
        text = (public / "index.html").read_text("utf-8")
        film = re.search(r'<section class="film".*?</section>', text, re.S)[0]
        scenes = len(re.findall(r'<div class="sc"', film))
        self.assertEqual(len(re.findall(r'<article data-num="\d+">', film)), scenes)
        self.assertEqual(re.findall(r'<li><button type="button" data-film="(\d)">', film), [str(i) for i in range(scenes)])
        script = (public / "js/site.js").read_text("utf-8")
        intro, step = map(float, re.search(r"INTRO = ([\d.]+), STEP = ([\d.]+)", script).groups())
        height = re.search(r"\.film\{[^}]*height:(\d+)svh", (public / "css/site.css").read_text("utf-8"))[1]
        self.assertEqual(int(height), round(100 * (1 + intro + step * scenes)))
        # The demo is the main thing on the page: it follows within four screens, or by one press.
        self.assertLessEqual(int(height), 400)
        self.assertIn('href="#demo"', film)

    def test_the_way_to_start_begins_with_the_demo_and_ends_with_a_server_of_ones_own(self):
        text = (Path(__file__).parent / "public/pochaty/index.html").read_text("utf-8")
        main = re.search(r"<main.*?</main>", text, re.S)[0]
        order = [main.index(part) for part in ('href="/demo/"', "systemer.agency/meeting", 'href="/login#/login"', 'href="/kod/#server"')]
        self.assertEqual(order, sorted(order))

    def test_the_home_page_shows_the_program_before_the_demo_is_opened(self):
        text = (Path(__file__).parent / "public/index.html").read_text("utf-8")
        demo = re.search(r'<section class="pk pk-demo band c-desk" id="demo">.*?</section>', text, re.S)[0]
        # It plays by itself, so it is silent, and it is downloaded only when seen (site.js).
        video = re.search(r"<video ([^>]*)>", demo)[1]
        for part in ("muted", "playsinline", 'preload="none"', 'poster="/img/', 'aria-label="'):
            self.assertIn(part, video)
        for company in ("trade", "fop", "it"):
            with self.subTest(company=company):
                self.assertIn(f'href="/demo/?company={company}"', demo)
                self.assertRegex(demo, rf'<img [^>]*src="/img/demo-{company}\.webp\?v=\w+"[^>]*alt="[^"]+"')

    def test_the_check_mark_is_never_a_bullet_or_a_choice(self):
        # docs/brand: the check mark stands only where something has really been checked.
        tick = r'<svg class="(?:tk|v-tick)\b'
        public = Path(__file__).parent / "public"
        for page in sorted(public.rglob("*.html")):
            text = page.read_text("utf-8")
            with self.subTest(page=str(page.relative_to(public))):
                self.assertEqual(re.findall(rf"<li(?:\s[^>]*)?>\s*{tick}", text), [])
                # A choice is shown by ink: a radio button and a check box alike.
                self.assertEqual(re.findall(rf'<input type="(?:radio|checkbox)"[^>]*>\s*(?:<span[^>]*>\s*)?{tick}', text), [])

    def test_the_logo_and_the_check_mark_are_those_of_the_brandbook(self):
        site = Path(__file__).parent
        master = site.parent / "docs/brand/logos/virno"

        def drawn(name):
            text = (master / f"{name}.svg").read_text("utf-8")
            return re.search(r'viewBox="([^"]+)"', text)[1], re.findall(r'<path [^>]*?d="([^"]+)"', text)

        box, word = drawn("virno-logo")
        for part in ("header", "footer"):
            with self.subTest(part=part):
                logo = re.search(r'<a class="v-logo".*?</a>', (site / f"src/{part}.html").read_text("utf-8"), re.S)[0]
                self.assertIn(f'viewBox="{box}"', logo)
                self.assertEqual(re.findall(r' d="([^"]+)"', logo), word)
        box, (tick,) = drawn("halochka")
        _, (small,) = drawn("halochka-dribna")
        script = (site / "public/js/site.js").read_text("utf-8")
        self.assertIn(f"TICK = '{tick}', TB = [{', '.join(box.split())}]", script)
        self.assertIn(f"new Path2D('{small}')", script)
        self.assertIn(f"viewBox='{box}'%3E%3Cpath d='{tick}'", (site / "public/css/site.css").read_text("utf-8"))
        for page in sorted((site / "public").rglob("*.html")):
            with self.subTest(page=str(page.relative_to(site))):
                for svg in re.findall(r'<svg class="(?:tk|fin-t|v-tick)\b.*?</svg>', page.read_text("utf-8"), re.S):
                    self.assertIn(f'viewBox="{box}"', svg)
                    if "#i-tk" not in svg:
                        self.assertIn(f'd="{tick}"', svg)
        home = (site / "public/index.html").read_text("utf-8")
        self.assertIn(f'<path id="i-tk" d="{tick}"', home)
        self.assertEqual((site / "public/img/favicon.svg").read_bytes(), (master / "favicon.svg").read_bytes())

    def test_a_page_has_one_green_band_at_its_end_and_a_header_on_paper(self):
        """docs/brand: a green band stands where the matter is finished, and there is only one.
        The scene of the home page is the one exception."""
        public = Path(__file__).parent / "public"
        for page in sorted(public.rglob("*.html")):
            name = str(page.relative_to(public))
            if name == "index.html":
                continue
            with self.subTest(page=name):
                main = re.search(r"<main.*?</main>", page.read_text("utf-8"), re.S)[0]
                header = re.search(r'<section class="top\b.*?</section>', main, re.S)
                if header:
                    self.assertNotRegex(header[0], r'class="flood|<canvas|data-shape')
                sections = re.findall(r'<section class="([^"]*)"', main)
                green = [c for c in sections if {"fin", "v-section--done"} & set(c.split())]
                self.assertLessEqual(len(green), 1)
                if green:
                    self.assertEqual(sections[-1], green[0])

    def test_the_website_keeps_the_type_scale_and_the_weights_of_the_brandbook(self):
        root = Path(__file__).parent
        tokens = json.loads((root.parent / "docs/brand/tokens.json").read_text("utf-8"))
        styles = [style for group in tokens["type"]["groups"] for style in group["styles"]]
        scale = {int(style["fontSize"][:-2]) for style in styles}
        weights = {str(style["fontWeight"]) for style in styles}
        css = re.sub(r"/\*.*?\*/|@font-face\{[^}]*\}", "", (root / "public/css/site.css").read_text("utf-8"), flags=re.S)
        for selector, body in re.findall(r"([^{}]+)\{([^{}]*)\}", css):
            # The window of the program on the pages looks as the program does, not as the website.
            if ".app" in selector:
                continue
            with self.subTest(rule=selector.strip()):
                for weight in re.findall(r"(?:font-weight:\s*|font:\s*)(\d{3})\b", body):
                    self.assertIn(weight, weights)
                for size in re.findall(r"(?:font-size:\s*|font:\s*\d{3} )(\d+)px", body):
                    self.assertIn(int(size), scale)

    def test_the_website_takes_its_colours_shapes_and_icons_from_the_brandbook(self):
        root = Path(__file__).parent
        brand = root.parent / "docs/brand"
        tokens = json.loads((brand / "tokens.json").read_text("utf-8"))
        css = (root / "public/css/site.css").read_text("utf-8")
        variables = dict(re.findall(r"--([\w-]+):([^;}]+)", re.search(r":root\{[^}]*\}", css)[0]))
        colours = {token["name"]: token["value"]["light"] for token in tokens["color"]["tokens"]}
        values = {token["name"]: token["value"] for part in ("spacing", "radius", "layout") for token in tokens[part]["tokens"]}
        own = {name: value for name, value in variables.items() if name in colours | values}
        self.assertLessEqual({"done", "ink", "paper", "white", "muted", "radius-card", "radius-page", "inset", "space-9"}, set(own))
        self.assertEqual(own, {name: (colours | values)[name] for name in own})
        sections = {name.removeprefix("section-") for name in colours if re.fullmatch(r"section-(?!.*-(?:dark|pale)$).+", name)}
        self.assertEqual(len(sections), 13)
        for name in sorted(sections - {"closing"}):  # the green one is the colour of the last band
            with self.subTest(section=name):
                found = re.search(rf"\.c-{name}\{{--c:(#\w+);--c-dark:(#\w+);--c-pale:(#\w+)\}}", css)
                self.assertEqual(found.groups(), tuple(colours[f"section-{name}{part}"] for part in ("", "-dark", "-pale")))
        icons = sorted((root / "public/img/icons").glob("*.svg"))
        pages = "".join(page.read_text("utf-8") for page in (root / "public").rglob("*.html"))
        self.assertEqual({icon.name for icon in icons}, set(re.findall(r"/img/icons/([\w-]+\.svg)", pages)))
        for icon in icons:
            with self.subTest(icon=icon.name):
                self.assertEqual(icon.read_bytes(), (brand / "icons" / icon.name).read_bytes())

    def test_the_page_of_the_brandbook_shows_the_colours_of_the_tokens_and_files_that_exist(self):
        brand = Path(__file__).parent.parent / "docs/brand"
        tokens = json.loads((brand / "tokens.json").read_text("utf-8"))
        text = (brand / "brandbook.html").read_text("utf-8")
        known = {token["value"]["light"] for token in tokens["color"]["tokens"]}
        # Two more letters are the opacity of a tile of glass or a shadow.
        found = {colour[:7] for colour in re.findall(r"#[0-9A-F]{6}(?:[0-9A-F]{2})?\b", text)}
        self.assertEqual(found - known, set())
        for section in re.findall(r"\['([\w-]+)','[^']+','(#\w{6})','(#\w{6})','(#\w{6})'\]", text):
            with self.subTest(section=section[0]):
                names = [f"section-{section[0]}{part}" for part in ("", "-dark", "-pale")]
                values = {token["name"]: token["value"]["light"] for token in tokens["color"]["tokens"]}
                self.assertEqual(list(section[1:]), [values[name] for name in names])
        for path in re.findall(r"(?:src|href)=\"([^\"#$:]+)\"|url\(([^)]+)\)", text):
            with self.subTest(file="".join(path)):
                self.assertTrue((brand / "".join(path)).exists())

    def test_a_coloured_sheet_of_a_page_has_one_of_the_colours_of_the_sections(self):
        """docs/brand: paper, then a sheet in the colour of a section, then white cards."""
        public = Path(__file__).parent / "public"
        sections = set(re.findall(r"\.c-([\w-]+)\{--c:", (public / "css/site.css").read_text("utf-8")))
        for page in sorted(public.rglob("*.html")):
            with self.subTest(page=str(page.relative_to(public))):
                text = page.read_text("utf-8")
                for classes in re.findall(r'<section class="([^"]*)"', text):
                    names = classes.split()
                    colours = [name for name in names if name.startswith("c-")]
                    self.assertEqual(len(colours), int("band" in names), classes)
                    self.assertLessEqual({name.removeprefix("c-") for name in colours}, sections)
                # A sheet that goes on into the next one is of the same colour.
                parts = re.findall(r'<section class="([^"]*)"', text)
                for before, after in zip(["", *parts], [*parts, ""]):
                    self.assertEqual("open" in before.split(), "join" in after.split(), (before, after))
                    if "open" in before.split():
                        self.assertEqual(re.findall(r"\bc-[\w-]+", before), re.findall(r"\bc-[\w-]+", after))

    def test_the_help_is_searched_from_the_first_screen_and_a_button_of_the_demo_says_what_it_opens(self):
        public = Path(__file__).parent / "public"
        text = (public / "dovidka/index.html").read_text("utf-8")
        header = re.search(r'<section class="top\b.*?</section>', text, re.S)[0]
        self.assertRegex(header, r'data-help-search hidden><label for="([\w-]+)">[^<]+</label><input id="\1" type="search"')
        self.assertIn('id="dov-n" role="status"', text)
        for page, button in (("demo/index.html", r'data-company="(\w+)">([^<]+)</button>'),
                             ("index.html", r'class="v-btn" href="/demo/\?company=(\w+)">([^<]+)</a>')):
            with self.subTest(page=page):
                names = dict(re.findall(button, (public / page).read_text("utf-8")))
                self.assertEqual(names, {"trade": "Відкрити торгівлю", "fop": "Відкрити ФОП", "it": "Відкрити IT-компанію"})

    def test_the_packages_agree_with_their_cards_and_nothing_says_the_program_is_free(self):
        """A package on the server of a client is cheaper than on ours, and the cards show the cheapest."""
        public = Path(__file__).parent / "public"
        text = (public / "tsiny/index.html").read_text("utf-8")
        table = re.search(r'<table class="cmp trf">.*?</table>', text, re.S)[0]
        ours, theirs = (
            [int(n.replace("&nbsp;", "")) for n in re.findall(rf'data-l="{label} сервер, грн/міс">([^<]+)<', table)]
            for label in ("Наш", "Ваш")
        )
        self.assertEqual(len(ours), 4)
        self.assertTrue(all(b < a for a, b in zip(ours, theirs, strict=True)))
        for prices in (ours, theirs):
            self.assertEqual(prices, sorted(prices))
            self.assertIn(f'<p class="pr">від {prices[0]}</p>', text)
        description = re.search(r'name="description" content="([^"]+)"', text)[1]
        self.assertEqual(text.count("перші 30 днів безкоштовно</p>"), 2)
        for price in (ours[0], theirs[0]):
            self.assertIn(f"від {price} грн", description)
        for page in sorted(public.rglob("*.html")):
            with self.subTest(page=str(page.relative_to(public))):
                self.assertIsNone(re.search(r"програма безкоштовна|назавжди", page.read_text("utf-8"), re.I))

    def test_the_payment_asks_for_the_prices_of_the_packages(self):
        """The service charges by packages.json; both pages show the same sums and names."""
        root = Path(__file__).parent
        packages = json.loads((root.parent / "hosting/billing/packages.json").read_text("utf-8"))
        page = (root / "public/oplata/index.html").read_text("utf-8")
        choice = re.findall(r'name="package" value="(\w+)" data-ours="(\d+)" data-own="(\d+)"[^>]*><span>(\w+),', page)
        self.assertEqual(choice, [(p["code"], str(p["ours"]), str(p["own"]), p["name"]) for p in packages])
        chosen = re.search(r'data-ours="(\d+)"[^>]* checked', page)[1]
        self.assertIn(f"<b data-sum>{chosen}</b>", page)
        table = re.search(r'<table class="cmp trf">.*?</table>', (root / "public/tsiny/index.html").read_text("utf-8"), re.S)[0]
        rows = re.findall(r'<th scope="row">(\w+)</th>.*?Наш сервер[^>]*>([^<]+)<.*?Ваш сервер[^>]*>([^<]+)<', table)
        shown = [(name, *(int(n.replace("&nbsp;", "")) for n in sums)) for name, *sums in rows]
        self.assertEqual(shown, [(p["name"], p["ours"], p["own"]) for p in packages])

    def test_the_button_of_the_payment_has_a_name_the_bank_allows(self):
        """The brandbook of the acquiring lists the names and forbids to put its own brands there."""
        page = (Path(__file__).parent / "public/oplata/index.html").read_text("utf-8")
        names = re.findall(r"<button[^>]* data-pay[^>]*>([^<]+)</button>", page)
        self.assertEqual(names, ["Оплата карткою (GooglePay, ApplePay)"] * 2)
        self.assertIsNone(re.search(r"monobank|\bmono\b|plata by|>plata<", page, re.I))

    def test_open_source_is_told_on_one_page_only(self):
        public = Path(__file__).parent / "public"
        words = re.compile(r"AGPL|ліцензі|open.?source|github\.com|chekchek|відкрит\w* код|код\w* (?:\w+ )?відкрит", re.I)
        for page in sorted(public.rglob("*.html")):
            text = page.read_text("utf-8")
            with self.subTest(page=str(page.relative_to(public))):
                if page.parent.name == "kod":
                    for part in ("AGPL-3.0", "github.com/Systemer-agency/virno", "chekchek Community Edition"):
                        self.assertIn(part, text)
                else:
                    self.assertIsNone(words.search(text))
                self.assertRegex(re.search(r"<footer.*?</footer>", text, re.S)[0], r'href="[^"]*/kod/"')

    def test_the_website_runs_no_script_of_others(self):
        """The website shares the address with the program, whose session a script could read."""
        public = Path(__file__).parent / "public"
        for page in public.rglob("*.html"):
            with self.subTest(page=str(page.relative_to(public))):
                scripts = re.findall(r"<script\b([^>]*)>", page.read_text("utf-8"))
                self.assertTrue(scripts)
                for script in scripts:
                    self.assertRegex(script, r'^ src="/js/\w+\.js\?v=[0-9a-f]{10}"$')
                self.assertNotRegex(page.read_text("utf-8"), r"<iframe\b")

    def test_the_policy_lets_the_chat_in_as_a_frame_only(self):
        caddy = (Path(__file__).parent.parent / "deploy/Caddyfile").read_text("utf-8")
        website, demo = (
            {name: values for name, *values in map(str.split, policy.split(";"))}
            for policy in re.findall(r'Content-Security-Policy "([^"]+)"', caddy)
        )
        self.assertIn("(website_headers)", caddy[: caddy.index("Content-Security-Policy")])
        self.assertEqual(website.pop("frame-src"), [self.chat()[0]])
        self.assertEqual(website["default-src"], ["'self'"])
        for name in ("script-src", "script-src-elem", "connect-src", "worker-src"):
            self.assertNotIn(name, website)  # as default-src says
        self.assertNotIn("http", str(website))
        self.assertNotIn(self.chat()[0], str(demo))  # nor is chat.js on that page

    def test_every_link_to_the_chat_works_without_the_script(self):
        public, address = Path(__file__).parent / "public", "".join(self.chat())
        for page in public.rglob("*.html"):
            text = page.read_text("utf-8")
            with self.subTest(page=str(page.relative_to(public))):
                links = re.findall(r"<a [^>]*data-chat[^>]*>", text)
                self.assertEqual({re.search(r'href="([^"]*)"', a)[1] for a in links}, {address})
                self.assertEqual(text.count("https://start.usesupporter.app"), len(links))
                self.assertIn("data-chat", re.search(r"<footer.*?</footer>", text, re.S)[0])
        for name in ("tsiny", "vprovadzhennia", "pochaty", "dovidka"):
            main = re.search(r"<main.*?</main>", (public / name / "index.html").read_text("utf-8"), re.S)[0]
            self.assertIn("data-chat", main)

    def test_the_chat_listens_to_its_own_frame_only(self):
        script = (Path(__file__).parent / "public/js/chat.js").read_text("utf-8")
        listener = script[script.index("addEventListener('message'") :]
        guard = "if (!frame || e.origin !== ORIGIN || e.source !== frame.contentWindow) return;"
        self.assertLess(listener.index(guard), listener.index("e.data"))
        self.assertEqual(re.findall(r"postMessage\(.*, (.+?)\);", script), ["ORIGIN"])
        sandbox = re.search(r"'sandbox', '([^']+)'", script)[1].split()
        self.assertFalse([rule for rule in sandbox if "top-navigation" in rule])
        for way in ("'script'", "eval(", "innerHTML", "import("):
            self.assertNotIn(way, script)

    def test_the_chat_asks_for_nothing_before_a_hand_is_on_its_button(self):
        script = (Path(__file__).parent / "public/js/chat.js").read_text("utf-8")
        calls = re.findall(r"(?<!function )\b(soon|load)(?=\(\)|,|\))", script)
        # Loaded by show() and soon(); soon() by a pointer that stays, by a press and in a tab that has talked.
        self.assertEqual(sorted(calls), ["load", "load", "soon", "soon", "soon", "soon"])
        self.assertIn("if (e.pointerType === 'mouse' && way(e)) near = setTimeout(soon, NEAR);", script)
        self.assertIn("document.addEventListener('pointerdown', function (e) { if (way(e)) soon(); });", script)
        self.assertIn("closest('.chat-b,a[data-chat]')", script)
        self.assertIn("if (talked()) { if (document.readyState === 'complete') soon(); else addEventListener('load', soon); }", script)
        self.assertEqual(script.count("frame.src ="), 1)

    def test_the_chat_wears_the_colours_of_the_brand(self):
        root = Path(__file__).parent
        script = (root / "public/js/chat.js").read_text("utf-8")
        look = dict(re.findall(r"'?([\w-]+)'?: '(#\w+|\d+px)'", re.search(r"var LOOK = \{(.*?)\};", script)[1]))
        tokens = json.loads((root.parent / "docs/brand/tokens.json").read_text("utf-8"))
        palette = {c for t in tokens["color"]["tokens"] for c in t["value"].values()}
        self.assertGreater(len(look), 10)
        for name, value in look.items():
            with self.subTest(token=name):
                if name.startswith("radius"):
                    self.assertIn(value, {t["value"] for t in tokens["radius"]["tokens"]})
                else:
                    self.assertIn(value[:7], palette)  # the two digits after it are the opacity

    def test_the_face_of_the_chat_is_the_helper_of_the_brand_book(self):
        root = Path(__file__).parent
        drawn = (root.parent / "docs/brand/helper/vitaietsia.svg").read_text("utf-8")
        face = (root / "public/img/pomichnyk.svg").read_text("utf-8")
        colour = re.search(r"\.chat\{--c:(#\w{6});", (root / "public/css/site.css").read_text("utf-8"))[1]
        circle = re.search(r'<radialGradient id="ag".*?</radialGradient>', drawn)[0]
        self.assertEqual(face, drawn.replace(circle, circle.replace("#FFFFFF", colour)))

    def test_the_chat_is_never_told_the_key_of_a_client(self):
        """/oplata/?k=<key> lets its holder see and cancel a payment, so no query of a page leaves it."""
        root = Path(__file__).parent
        script = re.sub(r"/\*.*?\*/", "", (root / "public/js/chat.js").read_text("utf-8"), flags=re.S)
        self.assertIn("function here() { return location.origin + location.pathname; }", script)
        self.assertEqual(re.findall(r"location\.\w+", script), ["location.origin", "location.pathname"])
        self.assertNotRegex(script, r"\blocation(?!\.(?:origin|pathname)\b)|document\.(?:URL|documentURI|baseURI|referrer)")
        # What the script says to the frame, and the address of the chat in the panel and in a tab.
        self.assertEqual(script.count("encodeURIComponent(here())"), 2)
        self.assertIn("page: here() }", script)
        # The browser itself would tell another origin the whole address under a looser policy.
        caddy = (root.parent / "deploy/Caddyfile").read_text("utf-8")
        headers = caddy[caddy.index("(website_headers)") :]
        self.assertIn(re.search(r"Referrer-Policy (\S+)", headers)[1], {"strict-origin-when-cross-origin", "same-origin", "no-referrer"})
        for page in (root / "public").rglob("*.html"):
            self.assertNotRegex(page.read_text("utf-8"), r"referrerpolicy|name=\"referrer\"")

    def test_the_button_of_the_chat_gives_way_to_the_payment(self):
        root = Path(__file__).parent / "public"
        busy = re.search(r"querySelector\('(\.rail,#(\w+))'\)", (root / "js/chat.js").read_text("utf-8"))[2]
        payment = re.search(rf'<section [^>]*id="{busy}".*?</section>', (root / "oplata/index.html").read_text("utf-8"), re.S)[0]
        self.assertEqual(payment.count(" data-pay"), 2)
        self.assertEqual(payment.count('class="p-sum"'), 2)

    def test_a_silent_chat_names_the_contacts_of_the_footer(self):
        public = Path(__file__).parent / "public"
        script = (public / "js/chat.js").read_text("utf-8")
        self.assertEqual(re.findall(r'\.v-footer a\[href\^="([^"]+)"\]', script), ["https://t.me/", "tel:"])
        self.assertNotRegex(script, r"\+380|krupka")  # the footer is the only place of them
        for page in public.rglob("*.html"):
            text = page.read_text("utf-8")
            if "/js/chat.js" not in text:
                continue
            with self.subTest(page=str(page.relative_to(public))):
                footer = re.search(r'<footer class="v-footer.*?</footer>', text, re.S)[0]
                for way in ("https://t.me/", "tel:"):
                    self.assertEqual(footer.count(f'href="{way}'), 1)

    def chat(self):
        """The origin of the chat and the path of its page, as js/chat.js has them."""
        script = (Path(__file__).parent / "public/js/chat.js").read_text("utf-8")
        return re.search(r"ORIGIN = '(https://[^/']+)';\s+var ADDRESS = ORIGIN \+ '(/chat/[0-9a-f-]{36})'", script).groups()

    def test_the_film_shows_the_menu_of_the_program(self):
        root = Path(__file__).parent.parent
        sections = {}
        for file in ("engine/crates/engine/src/accounting/sections.rs", "modules/localtax/backend/src/sections.rs"):
            found = re.findall(r'SectionMeta::new\(\s*[\w:.()]+,\s*"([^"]+)",\s*"\w+",\s*(\d+)',
                               (root / file).read_text("utf-8"))
            sections.update((name, int(order)) for name, order in found)
        self.assertIn("Продаж", sections)
        menu = re.search(r"<aside.*?</aside>", self.film(), re.S)[0]
        shown = [name for name in re.findall(r'<p data-m="\d+"><img src="/img/icons/[^"]+" alt=""><span>([^<>]+)</span></p>', menu) if name in sections]
        # «Довідники» are on the page of «Адміністрування» and have no entry of their own.
        self.assertEqual(shown, sorted(sections.keys() - {"Довідники"}, key=sections.get))
        self.assertIn("Вийти</div></aside>", menu)

    def test_every_icon_of_the_film_is_drawn(self):
        film = self.film()
        used, drawn = set(re.findall(r'<use href="#([^"]+)"', film)), set(re.findall(r'<(?:symbol|path) id="([^"]+)"', film))
        self.assertTrue(used)
        self.assertEqual(used, drawn)

    def film(self):
        text = (Path(__file__).parent / "public/index.html").read_text("utf-8")
        return re.search(r'<section class="film".*?</section>', text, re.S)[0]


if __name__ == "__main__":
    unittest.main()
