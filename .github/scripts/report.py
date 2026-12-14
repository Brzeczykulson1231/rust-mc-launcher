"""Zamienia log testów na adnotacje GitHub (widoczne w wynikach check-run)."""
import sys

path, title = sys.argv[1], sys.argv[2]
try:
    text = open(path, encoding="utf-8", errors="replace").read()
except OSError:
    text = "(brak pliku z logiem)"
lines = text.replace("\r", "").split("\n")

chunks = []
# Najważniejsze: sekcja "failures:" z cargo test i błędy kompilacji.
if "failures:" in text:
    start = text.index("failures:")
    chunks.append(text[start:start + 30000])
errs = [i for i, l in enumerate(lines) if l.startswith("error") or "panicked at" in l]
for i in errs[:8]:
    chunks.append("\n".join(lines[max(0, i - 3): i + 25]))
chunks.append("\n".join(lines[-120:]))

def enc(s):
    return s.replace("%", "%25").replace("\n", "%0A")

for n, c in enumerate(chunks[:10]):
    print(f"::error title={title} #{n + 1}::{enc(c[:40000])}")
