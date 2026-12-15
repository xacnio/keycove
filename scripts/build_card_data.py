"""Builds apps/desktop/data/cards.bin: the offline card issuer table.

usage: python scripts/build_card_data.py <binlist bins.csv> <turkey list.json> <out cards.bin>

Sources (see THIRD_PARTY_NOTICES.md):
  * bins.csv   - github.com/Techbuddie-Solutions/binlist-data, CC BY 4.0
  * list.json  - github.com/mamuk0/turkey-binlist-json, Apache-2.0 (Turkish ranges, preferred)

Ranges are kept on 8-digit prefixes. Turkish ranges win over the global table, narrower ranges
win over wider ones, and neighbouring ranges with the same answer are merged.

File: b"KCC1", zlib(payload). payload: u32 string count, strings (u8 length + UTF-8; index 0 is
""), u32 range count, then columns: start u32[n], span u16[n], issuer u16[n], label u16[n],
network u8[n], kind u8[n], flags u8[n]. Little endian.
"""

import csv
import heapq
import json
import re
import struct
import sys
import zlib

# Network codes, shared with apps/desktop/src/cards.rs.
NETWORKS = {
    "VISA": 1, "MASTERCARD": 2, "AMERICAN EXPRESS": 3, "AMEX": 3, "TROY": 4, "DISCOVER": 5,
    "DINERS CLUB INTERNATIONAL": 6, "DINERS CLUB": 6, "JCB": 7, "CHINA UNION PAY": 8, "UNIONPAY": 8,
    "MAESTRO": 9, "NSPK MIR": 10, "MIR": 10, "RUPAY": 11, "ELO": 12,
}
KIND = {"CREDIT": 1, "DEBIT": 2, "PREPAID": 3, "CHARGE CARD": 4}
BUSINESS, VIRTUAL, COBADGE = 1, 2, 4

# Display names for Turkish issuers, matched on the folded official name.
TR_NAMES = [
    ("GARANTI", "Garanti BBVA"), ("YAPI VE KREDI", "YapÄ± Kredi"), ("YAPI KREDI", "YapÄ± Kredi"),
    ("ZIRAAT KATILIM", "Ziraat KatÄ±lÄ±m"), ("ZIRAAT", "Ziraat BankasÄ±"), ("VAKIF KATILIM", "VakÄ±f KatÄ±lÄ±m"),
    ("VAKIF", "VakÄ±fBank"), ("IS BANKASI", "Ä°ÅŸ BankasÄ±"), ("ISBANK", "Ä°ÅŸ BankasÄ±"), ("HALK", "Halkbank"),
    ("AKBANK", "Akbank"), ("DENIZ", "DenizBank"), ("QNB", "QNB"), ("FINANSBANK", "QNB"),
    ("TURK EKONOMI", "TEB"), ("BKM - TEB", "TEB"), ("ING", "ING"), ("KUVEYT", "Kuveyt TÃ¼rk"),
    ("TURKIYE FINANS", "TÃ¼rkiye Finans"), ("T. FINANS", "TÃ¼rkiye Finans"), ("TFKB", "TÃ¼rkiye Finans"),
    ("ALBARAKA", "Albaraka TÃ¼rk"), ("SEKERBANK", "Åekerbank"), ("ODEA", "Odeabank"), ("FIBABANK", "Fibabanka"),
    ("AKTIF", "Aktif Bank"), ("ALTERNATIF", "Alternatif Bank"), ("ANADOLU", "Anadolubank"), ("HSBC", "HSBC"),
    ("EMLAK KATILIM", "Emlak KatÄ±lÄ±m"), ("HAYAT FINANS", "Hayat Finans"), ("DUNYA KATILIM", "DÃ¼nya KatÄ±lÄ±m"),
    ("T.O.M. KATILIM", "T.O.M. KatÄ±lÄ±m"), ("TOM KATILIM", "T.O.M. KatÄ±lÄ±m"), ("TOM PAY", "Tom Pay"),
    ("POSTA", "PTT"), ("POSTAL AND TELEGRAPH", "PTT"), ("PTT", "PTT"), ("PAPARA", "Papara"),
    ("ININAL", "ininal"), ("TURKCELL", "Paycell"), ("TURK ELEKTRONIK PARA", "Param"), ("SIPAY", "Sipay"),
    ("BIRLESIK ODEME", "BirleÅŸik Ã–deme"), ("OZAN", "Ozan"), ("VODAFONE", "Vodafone Pay"), ("IYZI", "iyzico"),
    ("BELBIM", "Belbim"), ("MONEYPAY", "Moneypay"), ("PAYCORE", "PayCore"), ("ICBC", "ICBC Turkey"),
    ("GOLDEN GLOBAL", "Golden Global"), ("CITIBANK", "Citibank"), ("BURGAN", "Burgan Bank"),
    ("TURKLAND", "Turkland Bank"), ("TURKISH BANK", "Turkish Bank"), ("ARAP TURK", "A&T Bank"),
    ("TURKISH AIRLINES", "Turkish Airlines"),
]

LEGAL = re.compile(
    r"[ ,]+(A\.? ?S\.?|AS|T\.A\.S\.?|T\.A\.O\.?|ANONIM SIRKETI|N\.A\.?|LTD\.?|LIMITED|PLC|INC\.?|S\.A\.?|"
    r"S\.A\.B\.?|AG|GMBH|CO\.?|CORP\.?|CORPORATION|LLC|SPA|S\.P\.A\.?|B\.V\.?|N\.V\.?|A/S|AB|OY|OYJ|SA|SE)$",
    re.IGNORECASE,
)
KEEP_UPPER = {"ING", "HSBC", "QNB", "TEB", "PTT", "ICBC", "BBVA", "USA", "UK", "UAE", "BNP", "RBC", "TD",
              "PNC", "USAA", "BMO", "CIBC", "ANZ", "NAB", "DBS", "OCBC", "UOB", "SBI", "ICICI", "HDFC",
              "BPI", "BDO", "CIC", "BCP", "BBK", "NBK", "QIB", "ADCB", "FAB", "CBD", "RAK", "UBS", "BNY"}
FOLD = str.maketrans("Ã‡ÄÄ°IÃ–ÅÃœÃ§ÄŸÄ±iÃ¶ÅŸÃ¼", "CGIIOSUCGIIOSU")


def fold(text):
    return text.translate(FOLD).upper()


def tr_name(name):
    folded = fold(name)
    for key, display in TR_NAMES:
        if key in folded:
            return display
    return None


def strip_legal(name):
    name = name.strip().strip(",").strip()
    while True:
        cut = LEGAL.sub("", name).strip().strip(",").strip()
        if cut == name:
            return name
        name = cut


def title(name):
    words = []
    for word in strip_legal(name).split():
        bare = re.sub(r"[^A-Za-z]", "", word)
        if bare.upper() in KEEP_UPPER or (len(bare) <= 3 and not re.search(r"[AEIOUY]", bare.upper())):
            words.append(word.upper())
        else:
            words.append("-".join(part[:1].upper() + part[1:].lower() for part in word.split("-")))
    return " ".join(words)


TIERS = [("WORLD ELITE", "World Elite"), ("INFINITE", "Infinite"), ("SIGNATURE", "Signature"),
         ("CENTURION", "Centurion"), ("BLACK", "Black"), ("PLATINUM", "Platinum"), ("TITANIUM", "Titanium"),
         ("WORLD", "World"), ("GOLD", "Gold"), ("ELECTRON", "Electron"), ("CLASSIC", "Classic")]


def tier(category):
    upper = category.upper()
    for key, display in TIERS:
        if key in upper:
            return display
    return ""


def main():
    bins_csv, turkey_json, out = sys.argv[1:4]
    strings = {"": 0}

    def intern(text):
        text = text[:255]
        if text not in strings:
            strings[text] = len(strings)
        return strings[text]

    # (start, end, priority, issuer, label, network, kind, flags); lower priority wins.
    ranges = []
    for row in json.load(open(turkey_json, encoding="utf-8")):
        start = row["CardRangeStart"] // 10**5
        end = row["CardRangeEnd"] // 10**5
        bank = row.get("BankName", "")
        issuer = tr_name(bank) or title(bank) if bank else ""
        scheme = row["CardScheme"].upper()
        flags = (BUSINESS if row["IndividualBusiness"] == "Ticari" else 0)
        flags |= VIRTUAL if row["VirtualPhysical"] == "Sanal" else 0
        if "CO-BADGE" in scheme:
            flags |= COBADGE
        network = NETWORKS.get(scheme.split("/")[0].strip(), 0)
        kind = {"Kredi KartÄ±": 1, "Debit Kart": 2, "Ã–n Ã–demeli Kart": 3}.get(row["CardType"], 0)
        width = end - start
        ranges.append((start, end, (0, width), intern(issuer), intern(row.get("CardName") or ""), network, kind, flags))

    for row in csv.DictReader(open(bins_csv, encoding="utf-8")):
        digits = row["bin"]
        if not digits.isdigit():
            continue
        scale = 10 ** (8 - len(digits))
        start, end = int(digits) * scale, int(digits) * scale + scale - 1
        issuer = row["issuer"].strip()
        if row["alpha_2"] == "TR":
            issuer = tr_name(issuer) or title(issuer)
        else:
            issuer = title(issuer) if issuer else ""
        category = row["category"]
        if not issuer and not tier(category):
            continue
        kind = 3 if "PREPAID" in category.upper() else KIND.get(row["type"], 0)
        flags = BUSINESS if re.search(r"BUSINESS|CORPORATE|COMMERCIAL|PURCHASING|FLEET", category.upper()) else 0
        network = NETWORKS.get(row["brand"].split("/")[0].strip(), 0)
        ranges.append((start, end, (1, end - start), intern(issuer), intern(tier(category)), network, kind, flags))

    # Flatten: every 8-digit prefix belongs to the best range covering it. Between two breakpoints
    # the set of covering ranges does not change, and the heap top (after dropping ranges that
    # ended) is the best of them.
    points = sorted({r[0] for r in ranges} | {r[1] + 1 for r in ranges})
    ranges.sort(key=lambda r: r[0])
    segments = []
    active = []
    index = 0
    for left, right in zip(points, points[1:]):
        while index < len(ranges) and ranges[index][0] <= left:
            heapq.heappush(active, (ranges[index][2], index))
            index += 1
        while active and ranges[active[0][1]][1] < left:
            heapq.heappop(active)
        if not active:
            continue
        value = ranges[active[0][1]][3:]
        while left < right:
            last = segments[-1] if segments else None
            if last and last[1] == left - 1 and last[2] == value and last[1] - last[0] < 0xFFFF:
                last[1] = min(right - 1, last[0] + 0xFFFF)
                left = last[1] + 1
            else:
                end = min(right - 1, left + 0xFFFF)
                segments.append([left, end, value])
                left = end + 1

    table = sorted(strings, key=strings.get)
    payload = bytearray(struct.pack("<I", len(table)))
    for text in table:
        data = text.encode("utf-8")[:255]
        payload += bytes([len(data)]) + data
    payload += struct.pack("<I", len(segments))
    payload += b"".join(struct.pack("<I", s[0]) for s in segments)
    payload += b"".join(struct.pack("<H", s[1] - s[0]) for s in segments)
    payload += b"".join(struct.pack("<H", s[2][0]) for s in segments)
    payload += b"".join(struct.pack("<H", s[2][1]) for s in segments)
    payload += bytes(s[2][2] for s in segments)
    payload += bytes(s[2][3] for s in segments)
    payload += bytes(s[2][4] for s in segments)
    assert len(table) < 0x10000
    open(out, "wb").write(b"KCC1" + zlib.compress(bytes(payload), 9))
    print(f"strings {len(table)}, ranges {len(ranges)} -> segments {len(segments)}, payload {len(payload)} bytes")


main()
