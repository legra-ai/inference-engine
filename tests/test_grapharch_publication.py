"""Check the actual GraphArch site before it can be deployed to GitHub Pages."""

import functools
import json
import os
import posixpath
import re
from html.parser import HTMLParser
from pathlib import Path
import unittest
from urllib.parse import unquote, urlsplit


REPOSITORY = Path(__file__).resolve().parents[1]
ROOT = REPOSITORY / "output" / "grapharch"
SITE = ROOT / "site"
GUIDES = {
    "get-started/": "get-started",
    "guides/": "guides",
    "guides/what-is-inference/": "what-is-inference",
    "guides/forward-and-backward/": "forward-and-backward",
    "guides/hidden-connection/": "hidden-connection",
    "guides/choose-rules/": "choose-rules",
    "guides/files/": "files",
    "guides/check-data/": "check-data",
    "guides/rule-examples/": "guide-rule-examples",
    "guides/shape-examples/": "guide-shape-examples",
    "guides/python-and-node/": "python-and-node",
    "guides/small-machines/": "small-machines",
    "guides/share-output/": "share-output",
    "guides/troubleshooting/": "troubleshooting",
    "library/": "library",
    "install/": "install",
    "cli/": "cli",
    "equal-terms/": "equal-terms",
    "owl2-rl/": "owl2-rl",
    "alpha-scope/": "alpha-scope",
    "conformance/": "conformance",
    "profiles/": "profiles",
    "rdfs-inherited/": "rdfs-inherited",
    "rdfs-subclass/": "rdfs-subclass",
    "rdfs-source/": "rdfs-source",
    "rdfs-context/": "rdfs-context",
    "rdfs-targets/": "rdfs-targets",
    "rdfs-ground/": "rdfs-ground",
    "rdfs-schema/": "rdfs-schema",
    "shacl12/": "shacl12",
    "sparql-rl/": "sparql-rl",
    "publication/": "publication",
    "architecture/": "architecture",
}


class GraphArchPublicationTests(unittest.TestCase):
    def test_only_verified_main_pushes_deploy(self) -> None:
        workflow = (
            REPOSITORY / ".github" / "workflows" / "grapharch.yml"
        ).read_text(encoding="utf-8")
        main_push = "(github.event_name == 'push' || github.event_name == 'schedule' || github.event_name == 'workflow_dispatch') && github.ref == 'refs/heads/main'"
        build, deployment = workflow.split("  deploy:\n", 1)
        self.assertIn("  schedule:", workflow)
        self.assertIn("    - cron:", workflow)
        self.assertIn("  workflow_dispatch:", workflow)
        self.assertIn("grapharch build --strict . --output output/grapharch", build)
        self.assertRegex(
            build,
            r"(?m)^\s+- uses: EKGF/grapharch/\.github/actions/grapharch@latest(?:[ \t]+#[^\n]*)?$",
        )
        self.assertLess(
            build.index("Verify documentation"), build.index("upload-pages-artifact")
        )
        self.assertIn(f"if: {main_push}", build)
        self.assertIn("path: output/grapharch/site/", build)
        self.assertIn(f"if: {main_push}", deployment)
        self.assertIn("needs: documentation", deployment)
        self.assertIn("name: github-pages", deployment)
        self.assertIn("pages: write", deployment)
        self.assertIn("id-token: write", deployment)
        self.assertIn("uses: actions/deploy-pages@", deployment)

    def test_all_guides_have_searchable_routes(self) -> None:
        index = json.loads((SITE / "search-index.json").read_text(encoding="utf-8"))
        self.assertLessEqual(GUIDES.keys(), {entry["route"] for entry in index})
        for route in GUIDES:
            with self.subTest(route=route):
                self.assertTrue((SITE / route / "index.html").is_file())

    def article(self, route: str) -> str:
        page = (SITE / route / "index.html").read_text(encoding="utf-8")
        return page.split("<main", 1)[1].split("</main>", 1)[0]

    def test_home_is_a_landing_page(self) -> None:
        home = self.article("")
        for route in (
            "get-started/", "guides/", "guides/hidden-connection/", "guides/what-is-inference/", "guides/files/",
            "guides/check-data/", "guides/python-and-node/", "equal-terms/", "alpha-scope/",
        ):
            with self.subTest(route=route):
                self.assertIn(f'href="{route}"', home)
        self.assertNotIn('class="repository-sidebar"', (SITE / "index.html").read_text(encoding="utf-8"))
        class Text(HTMLParser):
            def __init__(self):
                super().__init__()
                self.words = []
            def handle_data(self, data):
                self.words.extend(data.split())
        text = Text()
        # Examples of code are not prose.
        text.feed(re.sub(r"<pre.*?</pre>", "", home, flags=re.DOTALL))
        self.assertLessEqual(len(text.words), 850, "Keep detailed explanations in the guides")

    def test_each_page_is_linked_from_the_page_above_it(self) -> None:
        above = {
            "guides/": ("equal-terms/", "owl2-rl/", "cli/", *(
                route for route in GUIDES if route.startswith("guides/") and route != "guides/"
            )),
            "library/": (
                "rdfs-inherited/", "rdfs-source/", "rdfs-context/", "rdfs-targets/",
                "rdfs-ground/", "rdfs-schema/", "shacl12/", "sparql-rl/",
            ),
            "readme/": (
                "get-started/", "guides/", "library/", "install/", "cli/", "alpha-scope/",
                "rdfs-subclass/", "conformance/", "profiles/", "publication/", "owl2-rl/",
            ),
        }
        for parent, routes in above.items():
            linked = {
                posixpath.normpath(posixpath.join(parent, link)) + "/"
                for link in re.findall(r'href="([^"#:]+)"', self.article(parent))
            }
            with self.subTest(parent=parent):
                self.assertLessEqual(set(routes), linked)

    def test_repository_chapter_and_canonical_topics_are_reachable(self) -> None:
        home = (SITE / "index.html").read_text(encoding="utf-8")
        for marker in (
            'class="repository-site"', 'class="repository-header"',
            'class="repository-tabs"',
            'data-search-index="search-index.json"',
            'href="repository/"', 'content="GraphArch"',
        ):
            with self.subTest(marker=marker):
                self.assertIn(marker, home)
        self.assertTrue((SITE / "style.css").is_file())
        chapter = (SITE / "repository" / "index.html").read_text(encoding="utf-8")
        navigation = '<nav aria-label="Repository">'
        self.assertIn(navigation, chapter)
        topics = chapter.split(navigation, 1)[1].split("</nav>", 1)[0]
        for topic in ("releases", "packages", "licensing", "contributing"):
            with self.subTest(topic=topic):
                self.assertIn(f'href="../repository/{topic}/"', topics)
                self.assertTrue((SITE / "repository" / topic / "index.html").is_file())

    def test_footer_contains_documentation_and_package_navigation(self) -> None:
        class Footer(HTMLParser):
            def __init__(self):
                super().__init__()
                self.inside = False
                self.count = 0
                self.navigation = set()
                self.links = set()

            def handle_starttag(self, tag, attrs):
                if tag == "footer":
                    self.inside = True
                    self.count += 1
                elif self.inside:
                    attributes = dict(attrs)
                    if tag == "nav":
                        self.navigation.add(attributes.get("aria-label"))
                    elif tag == "a":
                        self.links.add(attributes.get("href"))

            def handle_endtag(self, tag):
                if tag == "footer":
                    self.inside = False

        footer = Footer()
        footer.feed((SITE / "index.html").read_text(encoding="utf-8"))
        self.assertEqual(footer.count, 1)
        self.assertLessEqual(
            {"Footer documentation", "Repository resources"}, footer.navigation
        )
        self.assertLessEqual({
            "", "guides/", "install/", "cli/",
            "https://github.com/legra-ai/inference-engine",
            "https://github.com/legra-ai/inference-engine/issues",
            "https://crates.io/crates/inference-engine",
            "https://pypi.org/project/inference-engine/",
            "https://www.npmjs.com/package/inference-engine",
        }, footer.links)

    def test_retained_graph_has_public_guides_and_checkout_provenance(self) -> None:
        graph = (ROOT / "documentation.nq").read_text(encoding="utf-8")
        for identity in (*GUIDES.values(), "home", "contributing"):
            with self.subTest(identity=identity):
                self.assertTrue(f"<urn:inference-engine:docs:{identity}>" in graph, f"Missing guide: {identity}")
        self.assertIn("<https://ekgf.org/ontology/grapharch#SourceCheckout>", graph)
        for private_input in ("AGENTS.md", "AGENT-RDF12", "tests/fixtures/"):
            self.assertNotIn(private_input, graph)

    def test_generated_local_links_resolve(self) -> None:
        # Most links repeat on every page.
        exists = functools.cache(os.path.exists)
        class Links(HTMLParser):
            def __init__(self, page):
                super().__init__()
                self.page = page
                self.broken = []

            def handle_starttag(self, tag, attrs):
                for name, value in attrs:
                    if name not in ("href", "src") or not value:
                        continue
                    url = urlsplit(value)
                    if url.scheme or url.netloc or not url.path:
                        continue
                    destination = os.path.normpath(self.page.parent / unquote(url.path))
                    if not exists(destination):
                        self.broken.append(value)

        pages = list(SITE.rglob("*.html"))
        self.assertTrue(pages, "GraphArch did not produce any HTML pages")
        for page in pages:
            with self.subTest(page=page.relative_to(SITE)):
                parser = Links(page)
                parser.feed(page.read_text(encoding="utf-8"))
                self.assertFalse(parser.broken)


if __name__ == "__main__":
    unittest.main()
