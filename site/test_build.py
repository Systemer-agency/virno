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
        for f in ("css/site.css", "js/site.js", "js/demo.js", "img/favicon.svg", "img/favicon-32.png",
                  "img/apple-touch-icon-180.png", "fonts/IBMPlexSans-cyrillic.woff2"):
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


class Website(unittest.TestCase):
    """The pages as they are in site/public."""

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
        demo = re.search(r'<section class="pk pk-demo" id="demo">.*?</section>', text, re.S)[0]
        # It plays by itself, so it is silent, and it is downloaded only when seen (site.js).
        video = re.search(r"<video ([^>]*)>", demo)[1]
        for part in ("muted", "playsinline", 'preload="none"', 'poster="/img/', 'aria-label="'):
            self.assertIn(part, video)
        for company in ("trade", "fop", "it"):
            with self.subTest(company=company):
                self.assertIn(f'href="/demo/?company={company}"', demo)
                self.assertRegex(demo, rf'<img [^>]*src="/img/demo-{company}\.webp"[^>]*alt="[^"]+"')

    def test_the_tariffs_of_the_cloud_agree_with_each_other(self):
        """A year costs ten months, the card shows the cheapest tariff, and the program stays free."""
        text = (Path(__file__).parent / "public/tsiny/index.html").read_text("utf-8")
        table = re.search(r'<table class="cmp trf">.*?</table>', text, re.S)[0]
        month, year = (
            [int(n.replace("&nbsp;", "")) for n in re.findall(rf'data-l="{label}, грн">([^<]+)<', table)]
            for label in ("На місяць", "За рік")
        )
        self.assertEqual(len(month), 4)
        self.assertEqual(year, [10 * n for n in month])
        self.assertEqual(month, sorted(month))
        self.assertIn(f'<h3>virno в хмарі</h3><p>Сервер наш, перші 30 днів безкоштовно.</p><p class="pr">від {month[0]}</p>', text)
        self.assertIn(f"від {month[0]} грн на місяць", re.search(r'name="description" content="([^"]+)"', text)[1])
        self.assertIn('<p class="pr">$0</p><p class="hr">назавжди</p>', text)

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

    def test_the_film_shows_the_menu_of_the_program(self):
        root = Path(__file__).parent.parent
        sections = {}
        for file in ("engine/crates/engine/src/accounting/sections.rs", "modules/localtax/backend/src/sections.rs"):
            found = re.findall(r'SectionMeta::new\(\s*[\w:.()]+,\s*"([^"]+)",\s*"\w+",\s*(\d+)',
                               (root / file).read_text("utf-8"))
            sections.update((name, int(order)) for name, order in found)
        self.assertIn("Продаж", sections)
        menu = re.search(r"<aside.*?</aside>", self.film(), re.S)[0]
        shown = [name for name in re.findall(r"</svg>(?:<span>)?([^<>]+)<", menu) if name in sections]
        # The logo of the menu is «Головне», and «Довідники» are on the page of «Адміністрування»:
        # neither has an entry of its own.
        self.assertEqual(shown, sorted(sections.keys() - {"Головне", "Довідники"}, key=sections.get))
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
