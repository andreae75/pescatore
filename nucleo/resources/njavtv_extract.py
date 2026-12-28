#!/usr/bin/env python3
"""Estrae gli URL CDN (m3u8) dalla pagina HTML di nJAVTV.

Uso:  python njavtv_extract.py <url>
Output JSON su stdout: {"cdn_urls": ["https://...", ...]}
"""

import sys, json, re, string
from curl_cffi import requests


def estrai_url_cdn(html: str) -> list[str]:
    """Trova la chiamata eval() con JS Packer e decodifica gli URL CDN."""

    # 1. Trova l'ultimo eval(...) nella pagina (quello che contiene 'video.m3u8')
    target = re.search(r"eval\(\s*(\w+)\(", html)
    if not target:
        return []
    func_name = target.group(1)

    # Pattern per la chiamata a quella funzione con argomento stringa tra single quote
    pattern = rf"\b{re.escape(func_name)}\s*\(\s*'((?:[^'\\]|\\.)*?)'\)"
    match = re.search(pattern, html)
    if not match:
        return []

    # 2. Trova la chiusura }('...') con conteggio brace/paren
    start = match.start() + 1  # dopo l'apice della stringa
    idx = start
    brace_count = 0
    paren_count = 0

    while idx < len(html):
        ch = html[idx]
        if ch == '{':
            brace_count += 1
        elif ch == '}':
            brace_count -= 1
        elif ch == '(':
            paren_count += 1
        elif ch == ')':
            paren_count -= 1

        if brace_count == 0 and paren_count == 0:
            # Trovato la chiusura }('...')
            break
        idx += 1

    if brace_count != 0 or paren_count != 0:
        return []

    # 3. Analizza gli argomenti dopo }('packed_string', ... )
    end = idx + 1  # posizione dopo )
    args = []
    pos = start
    state = 'STRING'
    current_arg = ''
    escaped = False

    while pos < end and len(args) < 4:
        ch = html[pos]

        if escaped:
            current_arg += ch
            escaped = False
            pos += 1
            continue

        if ch == '\\':
            escaped = True
            current_arg += ch
            pos += 1
            continue

        if state == 'STRING' and ch == "'":
            args.append(current_arg)
            current_arg = ''
            state = 'WHITESPACE_OR_COMMA'
            pos += 1
            continue
        elif state == 'WHITESPACE_OR_COMMA':
            if ch in ',\t\r\n ':
                pos += 1
                continue
            else:
                state = 'VALUE'

        if state == 'VALUE':
            if ch == "'":
                current_arg += "'"
                state = 'END_QUOTED'
                pos += 1
                continue
            elif ch in ',)':
                args.append(current_arg)
                break
            else:
                current_arg += ch

        pos += 1

    if len(args) < 4 or not args[3]:
        return []

    # 4. Decodifica le URL con JS Packer base-36 + dizionario
    base_str = args[2]
    dictionary_str = args[3]
    try:
        base_val = int(base_str, 10) if base_str.isdigit() else 36
    except ValueError:
        return []

    dictionary = [d.strip() for d in dictionary_str.split('|')]
    digits = string.digits + string.ascii_lowercase

    def decoder(token: str) -> str:
        result = ''
        for ch in token:
            idx_val = digits.find(ch.lower())
            if 0 <= idx_val < len(dictionary):
                result += dictionary[idx_val]
            else:
                result += ch
        return result

    # Estrai token URL dalla stringa packed (pattern https://.../...)
    url_pattern = re.compile(r'https?://[^\s\']+')
    found_urls = []

    for match in url_pattern.finditer(args[1]):
        url = match.group(0)
        decoded = decoder(url)
        if '.m3u8' in decoded and 'playlist' in decoded or 'video.m3u8' in decoded:
            found_urls.append(decoded)

    return list(dict.fromkeys(found_urls))  # unique, preserving order


def main():
    url = sys.argv[1] if len(sys.argv) > 1 else ''
    if not url:
        print('Usage: njavtv_extract.py <url>', file=sys.stderr)
        sys.exit(1)

    headers = {
        'User-Agent': (
            'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 '
            '(KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36'
        ),
    }

    try:
        resp = requests.get(url, headers=headers, impersonate='chrome')
        html = resp.text
    except Exception as e:
        print(json.dumps({'error': str(e)}), file=sys.stdout)
        sys.exit(1)

    cdn_urls = estrai_url_cdn(html)
    result = {'cdn_urls': cdn_urls}
    print(json.dumps(result))


if __name__ == '__main__':
    main()
