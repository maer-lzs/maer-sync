# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""The guides and the compose file against the code they speak about."""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def pages(name):
    return [f"docs/{name}.md", f"docs/{name}.de.md"]


def service_environment():
    block = read("compose.yaml").split("\n  maer-sync-abruf:", 1)[0]
    return dict(re.findall(r"^      (MAER_SYNC_\w+): (.+)$", block, re.M))


class GuideTests(unittest.TestCase):
    def test_the_container_hands_on_every_setting_the_service_reads(self):
        read_by_service = set()
        for f in (ROOT / "src").glob("*.rs"):
            read_by_service |= set(re.findall(r'"(MAER_SYNC_[A-Z_]+)"', f.read_text(encoding="utf-8")))
        self.assertIn("MAER_SYNC_BIND", read_by_service)
        # The key lies beside the store, which is its default.
        self.assertEqual(read_by_service - {"MAER_SYNC_KEY"} - set(service_environment()), set())

    def test_the_operator_can_set_the_switches_of_the_container(self):
        for name in ("MAER_SYNC_PLAIN_WAYS", "MAER_SYNC_MAX_BODY_BYTES", "MAER_SYNC_KATALOG"):
            self.assertRegex(service_environment().get(name, ""), r"^\$\{" + name + ":-")

    def test_the_nginx_example_takes_what_the_service_takes(self):
        source = re.search(r"DEFAULT_MAX_BODY_BYTES: usize = ([\d* _]+);", read("src/wege.rs")).group(1)
        limit = 1
        for factor in source.replace("_", "").split("*"):
            limit *= int(factor)
        for page in pages("setup") + pages("container"):
            with self.subTest(page=page):
                blocks = re.findall(r"^    location (\S+) \{\n(.*?)^    \}", read(page), re.M | re.S)
                self.assertEqual([b[0] for b in blocks], ["/v1/changes", "/"])
                for _, body in blocks:
                    self.assertIn("proxy_set_header X-Real-IP $remote_addr;", body)
                size = re.search(r"client_max_body_size (\d+)m;", blocks[1][1])
                self.assertIsNotNone(size)
                self.assertGreaterEqual(int(size.group(1)) * 1024 * 1024, limit)

    def test_no_guide_copies_the_key_into_the_clone(self):
        found = 0
        for page in ["README.md", "README.de.md"] + pages("container"):
            for target in re.findall(r"cp maer-sync:\S+/identity\.key (\S+)", read(page)):
                found += 1
                self.assertTrue(target.startswith("~/"), f"{page} copies the key to {target}")
        self.assertGreaterEqual(found, 4)

    def test_no_guide_removes_volumes_without_naming_the_project(self):
        for page in ["README.md", "README.de.md"] + [str(p.relative_to(ROOT)) for p in (ROOT / "docs").glob("*.md")]:
            for line in re.findall(r"docker compose[^`\n]* down[^`\n]*-v\b", read(page)):
                self.assertIn(" -p ", line, page)

    def test_the_design_names_every_command_and_every_kind(self):
        commands = set(re.findall(r'^        Some\("([a-z][a-z-]*)"\) =>', read("src/main.rs"), re.M)) - {"serve"}
        self.assertIn("reset", commands)
        kinds = re.search(r"^kinds: (.+)$", read("CONTRACT.md"), re.M).group(1).split()
        for page in pages("design"):
            for name in sorted(commands) + kinds:
                self.assertIn(f"`{name}`", read(page), page)


if __name__ == "__main__":
    unittest.main()
