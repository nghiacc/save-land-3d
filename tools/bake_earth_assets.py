#!/usr/bin/env python3
"""
Bakes ultra-low-carbon, 100% public-domain real Earth assets for Save Land 3D:
  - rune-app/assets/earth_atlas.png  (2048x1024 crisp editorial physical relief & political borders)
  - rune-app/assets/earth_height.png (1024x512 grayscale elevation + bathymetry heightmap)
  - rune-app/src/world_cities.rs     (compact offline world city index for instant jump/search)

Sources (public domain / free open data, zero API keys):
  - Natural Earth 50m Land, Country Borders, Lakes, Rivers, and 110m Populated Places
  - AWS Open Data Terrarium z=3 global elevation & ocean bathymetry tiles

Pure Python stdlib (no PIL/numpy required).
"""

import concurrent.futures
import json
import math
import os
import struct
import sys
import urllib.request
import zlib

W = 2048
H = 1024
HW = 1024
HH = 512

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_ASSETS = os.path.join(REPO_ROOT, "rune-app", "assets")
OUT_CITIES = os.path.join(REPO_ROOT, "rune-app", "src", "world_cities.rs")

CACHE_DIR = os.environ.get(
    "SAVE_LAND_BAKE_CACHE",
    "/root/.gemini/antigravity-cli/brain/b01dd24e-cb39-40de-abce-d181d3c2329e/scratch/earth-bake",
)
NE_DIR = os.path.join(CACHE_DIR, "ne")
DEM_DIR = os.path.join(CACHE_DIR, "terrarium")

NE_FILES = [
    "ne_50m_land.geojson",
    "ne_50m_admin_0_boundary_lines_land.geojson",
    "ne_50m_lakes.geojson",
    "ne_50m_rivers_lake_centerlines.geojson",
    "ne_110m_populated_places_simple.geojson",
]


def ensure_downloads():
    os.makedirs(NE_DIR, exist_ok=True)
    os.makedirs(DEM_DIR, exist_ok=True)
    for fname in NE_FILES:
        dst = os.path.join(NE_DIR, fname)
        if not os.path.exists(dst) or os.path.getsize(dst) == 0:
            url = f"https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/{fname}"
            print(f"Downloading {fname}...")
            urllib.request.urlretrieve(url, dst)

    def fetch_tile(xy):
        x, y = xy
        p = os.path.join(DEM_DIR, f"{x}_{y}.png")
        if os.path.exists(p) and os.path.getsize(p) > 0:
            return
        url = f"https://s3.amazonaws.com/elevation-tiles-prod/terrarium/3/{x}/{y}.png"
        req = urllib.request.Request(url, headers={"User-Agent": "save-land-3d-baker/0.2"})
        with urllib.request.urlopen(req, timeout=20) as resp:
            with open(p, "wb") as f:
                f.write(resp.read())

    with concurrent.futures.ThreadPoolExecutor(max_workers=12) as ex:
        list(ex.map(fetch_tile, [(x, y) for x in range(8) for y in range(8)]))


def paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def decode_png_rgb(path):
    """Minimal pure-stdlib PNG decoder supporting 8-bit RGB/RGBA/Grayscale non-interlaced PNGs."""
    with open(path, "rb") as f:
        data = f.read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    pos = 8
    idat = bytearray()
    w = h = bdepth = ctype = 0
    while pos < len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        ctype_b = data[pos + 4 : pos + 8]
        chunk = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype_b == b"IHDR":
            w, h, bdepth, ctype, _, _, _ = struct.unpack(">IIBBBBB", chunk)
        elif ctype_b == b"IDAT":
            idat.extend(chunk)
        elif ctype_b == b"IEND":
            break
    assert bdepth == 8 and ctype in (2, 6, 0)
    bpp = {0: 1, 2: 3, 6: 4}[ctype]
    raw = zlib.decompress(bytes(idat))
    stride = w * bpp
    out = bytearray(h * w * 3)
    prev = bytearray(stride)
    cur = bytearray(stride)
    off = 0
    for y in range(h):
        ftype = raw[off]
        off += 1
        row_src = raw[off : off + stride]
        off += stride
        if ftype == 0:
            cur[:] = row_src
        elif ftype == 1:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                cur[i] = (row_src[i] + left) & 0xFF
        elif ftype == 2:
            for i in range(stride):
                cur[i] = (row_src[i] + prev[i]) & 0xFF
        elif ftype == 3:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                up = prev[i]
                cur[i] = (row_src[i] + ((left + up) >> 1)) & 0xFF
        elif ftype == 4:
            for i in range(stride):
                left = cur[i - bpp] if i >= bpp else 0
                up = prev[i]
                ul = prev[i - bpp] if i >= bpp else 0
                cur[i] = (row_src[i] + paeth(left, up, ul)) & 0xFF
        else:
            raise ValueError(f"Unsupported filter {ftype}")
        prev, cur = cur, prev
        row_out = y * w * 3
        if bpp == 3:
            out[row_out : row_out + w * 3] = prev
        elif bpp == 4:
            for x in range(w):
                si = x * 4
                di = row_out + x * 3
                out[di] = prev[si]
                out[di + 1] = prev[si + 1]
                out[di + 2] = prev[si + 2]
        else:
            for x in range(w):
                v = prev[x]
                di = row_out + x * 3
                out[di] = out[di + 1] = out[di + 2] = v
    return w, h, out


def encode_png(path, w, h, color_type, raw_rows):
    def chunk(tag, payload):
        return (
            struct.pack(">I", len(payload))
            + tag
            + payload
            + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", w, h, 8, color_type, 0, 0, 0)
    idat = zlib.compress(raw_rows, 9)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b""))


def load_global_dem():
    """Assembles the 8x8 Terrarium z=3 mosaic and samples to equirectangular (W, H) meters."""
    print("Decoding 64 Terrarium z=3 tiles...")
    mosaic = bytearray(2048 * 2048 * 3)
    for tx in range(8):
        for ty in range(8):
            tw, th, rgb = decode_png_rgb(os.path.join(DEM_DIR, f"{tx}_{ty}.png"))
            assert tw == 256 and th == 256
            for row in range(256):
                src_off = row * 256 * 3
                dst_off = ((ty * 256 + row) * 2048 + tx * 256) * 3
                mosaic[dst_off : dst_off + 256 * 3] = rgb[src_off : src_off + 256 * 3]

    print("Reprojecting Web Mercator DEM -> Equirectangular 2048x1024...")
    elev = [0.0] * (W * H)
    max_lat = 85.05112878
    for py in range(H):
        lat = 90.0 - (py + 0.5) * (180.0 / H)
        clamped_lat = max(-max_lat, min(max_lat, lat))
        lat_rad = math.radians(clamped_lat)
        merc_y = (1.0 - math.log(math.tan(lat_rad) + 1.0 / math.cos(lat_rad)) / math.pi) * 0.5
        my = max(0, min(2047, int(merc_y * 2047.0)))
        row_m = my * 2048 * 3
        row_e = py * W
        for px in range(W):
            idx = row_m + px * 3
            r = mosaic[idx]
            g = mosaic[idx + 1]
            b = mosaic[idx + 2]
            e = (r * 256.0 + g + b / 256.0) - 32768.0
            # Clamp polar Mercator voids slightly for Antarctica / Arctic
            if lat < -84.0:
                e = max(e, 1800.0)
            elev[row_e + px] = e
    return elev


def lonlat_to_px(lon, lat):
    x = (lon + 180.0) * (W / 360.0)
    y = (90.0 - lat) * (H / 180.0)
    return x, y


def fill_polygons(mask, geojson_path, value):
    """Scanline even-odd polygon filler handling MultiPolygon & interior holes cleanly."""
    with open(geojson_path, "r", encoding="utf-8") as f:
        data = json.load(f)

    # Bucket all polygon edges by scanline y for O(total_segments) speed
    scan_edges = [[] for _ in range(H)]

    def add_ring(ring):
        n = len(ring)
        if n < 3:
            return
        for i in range(n - 1):
            lon0, lat0 = ring[i][0], ring[i][1]
            lon1, lat1 = ring[i + 1][0], ring[i + 1][1]
            # Skip antimeridian wrap artifacts
            if abs(lon1 - lon0) > 180.0:
                continue
            x0, y0 = lonlat_to_px(lon0, lat0)
            x1, y1 = lonlat_to_px(lon1, lat1)
            if y0 == y1:
                continue
            if y0 > y1:
                x0, y0, x1, y1 = x1, y1, x0, y0
            yi_start = max(0, int(math.ceil(y0 - 0.5)))
            yi_end = min(H - 1, int(math.floor(y1 - 0.5)))
            if yi_start > yi_end:
                continue
            dx_dy = (x1 - x0) / (y1 - y0)
            for y in range(yi_start, yi_end + 1):
                ix = x0 + ((y + 0.5) - y0) * dx_dy
                scan_edges[y].append(ix)

    for feat in data["features"]:
        geom = feat.get("geometry")
        if not geom:
            continue
        gtype = geom["type"]
        coords = geom["coordinates"]
        if gtype == "Polygon":
            for ring in coords:
                add_ring(ring)
        elif gtype == "MultiPolygon":
            for poly in coords:
                for ring in poly:
                    add_ring(ring)

    for y in range(H):
        xs = scan_edges[y]
        if not xs:
            continue
        xs.sort()
        row = y * W
        for i in range(0, len(xs) - 1, 2):
            xa = max(0, int(math.ceil(xs[i] - 0.5)))
            xb = min(W - 1, int(math.floor(xs[i + 1] - 0.5)))
            if xa <= xb:
                for x in range(xa, xb + 1):
                    mask[row + x] = value


def draw_lines(buf, geojson_path, color_val, thick=False):
    with open(geojson_path, "r", encoding="utf-8") as f:
        data = json.load(f)

    def plot(px, py):
        if 0 <= px < W and 0 <= py < H:
            buf[py * W + px] = color_val
            if thick:
                if px + 1 < W:
                    buf[py * W + px + 1] = color_val
                if py + 1 < H:
                    buf[(py + 1) * W + px] = color_val

    def seg(lon0, lat0, lon1, lat1):
        if abs(lon1 - lon0) > 180.0:
            return
        x0, y0 = lonlat_to_px(lon0, lat0)
        x1, y1 = lonlat_to_px(lon1, lat1)
        steps = max(1, int(max(abs(x1 - x0), abs(y1 - y0)) * 1.15))
        dx = (x1 - x0) / steps
        dy = (y1 - y0) / steps
        for s in range(steps + 1):
            plot(int(round(x0 + dx * s)), int(round(y0 + dy * s)))

    def walk(line):
        for i in range(len(line) - 1):
            seg(line[i][0], line[i][1], line[i + 1][0], line[i + 1][1])

    for feat in data["features"]:
        geom = feat.get("geometry")
        if not geom:
            continue
        gtype = geom["type"]
        coords = geom["coordinates"]
        if gtype == "LineString":
            walk(coords)
        elif gtype == "MultiLineString":
            for ln in coords:
                walk(ln)


def clamp(v, lo, hi):
    return lo if v < lo else (hi if v > hi else v)


def lerp(a, b, t):
    return a + (b - a) * t


def lerp3(c0, c1, t):
    return (
        lerp(c0[0], c1[0], t),
        lerp(c0[1], c1[1], t),
        lerp(c0[2], c1[2], t),
    )


def smoothstep(e0, e1, x):
    t = clamp((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def pseudo_noise(lon, lat):
    return (
        math.sin(lon * 0.17 + lat * 0.11) * 0.35
        + math.sin(lon * 0.08 - lat * 0.23 + 1.4) * 0.35
        + math.cos(lon * 0.31 + lat * 0.29 - 0.7) * 0.30
    )


def write_cities_rs():
    with open(os.path.join(NE_DIR, "ne_110m_populated_places_simple.geojson"), "r", encoding="utf-8") as f:
        data = json.load(f)
    seen = set()
    rows = []
    for feat in data["features"]:
        props = feat["properties"]
        name = (props.get("name") or "").strip()
        country = (props.get("adm0name") or props.get("sov0name") or "").strip()
        pop = int(props.get("pop_max") or 0)
        lon, lat = feat["geometry"]["coordinates"][:2]
        if not name or not country:
            continue
        key = (name.lower(), country.lower())
        if key in seen:
            continue
        seen.add(key)
        rows.append((pop, name, country, round(lat, 4), round(lon, 4)))

    # Ensure key Save Land sanctuary hubs are present
    extras = [
        (9_300_000, "Ho Chi Minh City", "Vietnam", 10.8230, 106.6296),
        (8_400_000, "Hanoi", "Vietnam", 21.0285, 105.8542),
        (2_200_000, "Manaus", "Brazil", -3.1190, -60.0217),
        (650_000, "Portland", "United States", 45.5152, -122.6784),
        (545_000, "Lisbon", "Portugal", 38.7223, -9.1393),
        (1_460_000, "Kyoto", "Japan", 35.0116, 135.7681),
        (4_400_000, "Nairobi", "Kenya", -1.2921, 36.8219),
        (1_760_000, "Montreal", "Canada", 45.5017, -73.5673),
    ]
    for e in extras:
        key = (e[1].lower(), e[2].lower())
        if key not in seen:
            seen.add(key)
            rows.append(e)

    rows.sort(key=lambda r: (-r[0], r[1]))
    lines = [
        "//! Offline world city directory generated from public-domain Natural Earth 110m Populated Places.",
        "//! Instant zero-network city search; live `https://save.land/api/globe/search` handles any address.",
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct WorldCity {",
        "    pub name: &'static str,",
        "    pub country: &'static str,",
        "    pub lat: f64,",
        "    pub lng: f64,",
        "}",
        "",
        "pub const WORLD_CITIES: &[WorldCity] = &[",
    ]
    for _, name, country, lat, lon in rows[:240]:
        esc_n = name.replace("\\", "\\\\").replace('"', '\\"')
        esc_c = country.replace("\\", "\\\\").replace('"', '\\"')
        lines.append(
            f'    WorldCity {{ name: "{esc_n}", country: "{esc_c}", lat: {lat:.4f}, lng: {lon:.4f} }},'
        )
    lines.append("];")
    lines.append("")
    lines.append("pub fn search_offline(query: &str, limit: usize) -> Vec<WorldCity> {")
    lines.append("    let q = query.trim().to_ascii_lowercase();")
    lines.append("    if q.is_empty() { return Vec::new(); }")
    lines.append("    WORLD_CITIES")
    lines.append("        .iter()")
    lines.append("        .copied()")
    lines.append("        .filter(|c| c.name.to_ascii_lowercase().contains(&q) || c.country.to_ascii_lowercase().contains(&q))")
    lines.append("        .take(limit)")
    lines.append("        .collect()")
    lines.append("}")
    lines.append("")

    with open(OUT_CITIES, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    print(f"Wrote {OUT_CITIES} ({min(len(rows), 240)} cities)")


def main():
    os.makedirs(OUT_ASSETS, exist_ok=True)
    ensure_downloads()
    elev = load_global_dem()

    print("Rasterizing Natural Earth 50m land mask...")
    mask = bytearray(W * H)  # 0=ocean, 1=land, 2=lake
    fill_polygons(mask, os.path.join(NE_DIR, "ne_50m_land.geojson"), 1)
    print("Rasterizing Natural Earth 50m inland lakes...")
    fill_polygons(mask, os.path.join(NE_DIR, "ne_50m_lakes.geojson"), 2)

    print("Rasterizing Natural Earth 50m rivers & country borders...")
    rivers = bytearray(W * H)
    draw_lines(rivers, os.path.join(NE_DIR, "ne_50m_rivers_lake_centerlines.geojson"), 1, thick=False)
    borders = bytearray(W * H)
    draw_lines(borders, os.path.join(NE_DIR, "ne_50m_admin_0_boundary_lines_land.geojson"), 1, thick=False)

    # Editorial Cartographic Palette (National Geographic / Monument Valley physical relief atlas)
    OCEAN_DEEP = (20, 62, 86)
    OCEAN_MID = (30, 92, 118)
    OCEAN_SHELF = (56, 138, 152)
    OCEAN_COAST = (104, 178, 179)
    LAKE_COL = (68, 148, 168)
    RIVER_COL = (72, 152, 172)

    LAND_TROPICAL = (64, 128, 82)
    LAND_TEMPERATE = (102, 148, 96)
    LAND_MEADOW = (146, 170, 114)
    LAND_SAVANNA = (196, 182, 128)
    LAND_DESERT = (212, 186, 142)
    LAND_BOREAL = (76, 116, 92)
    LAND_TUNDRA = (162, 168, 152)
    LAND_ROCK = (148, 136, 122)
    LAND_SNOW = (232, 238, 240)
    COAST_INK = (216, 232, 224)
    BORDER_COL = (232, 226, 206)

    print("Compositing editorial physical relief earth_atlas.png (2048x1024)...")
    atlas_rows = bytearray()
    for y in range(H):
        lat = 90.0 - (y + 0.5) * (180.0 / H)
        abs_lat = abs(lat)
        row_off = y * W
        y_prev = max(0, y - 1) * W
        y_next = min(H - 1, y + 1) * W
        atlas_rows.append(0)  # PNG filter 0

        for x in range(W):
            idx = row_off + x
            lon = (x + 0.5) * (360.0 / W) - 180.0
            m = mask[idx]
            e = elev[idx]

            # Coastal adjacency check for razor-sharp shoreline ink edge
            xl = (x - 1) % W
            xr = (x + 1) % W
            is_coast = (
                m == 1
                and (
                    mask[row_off + xl] != 1
                    or mask[row_off + xr] != 1
                    or mask[y_prev + x] != 1
                    or mask[y_next + x] != 1
                )
            )
            near_coast = (
                m == 0
                and (
                    mask[row_off + xl] == 1
                    or mask[row_off + xr] == 1
                    or mask[y_prev + x] == 1
                    or mask[y_next + x] == 1
                    or (x >= 2 and mask[row_off + (x - 2)] == 1)
                    or (x + 2 < W and mask[row_off + (x + 2)] == 1)
                    or (y >= 2 and mask[(y - 2) * W + x] == 1)
                    or (y + 2 < H and mask[(y + 2) * W + x] == 1)
                )
            )

            # Real elevation gradient for NW-sun hillshading
            e_l = elev[row_off + xl]
            e_r = elev[row_off + xr]
            e_u = elev[y_prev + x]
            e_d = elev[y_next + x]
            lat_scale = max(0.35, math.cos(math.radians(lat)))
            gx = (e_r - e_l) / (3400.0 * lat_scale)
            gy = (e_d - e_u) / 3400.0
            nx, ny, nz = -gx, -gy, 1.0
            nlen = math.sqrt(nx * nx + ny * ny + nz * nz)
            nx, ny, nz = nx / nlen, ny / nlen, nz / nlen
            # Crisp northwest cartographic relief light
            shade = clamp(nx * -0.58 + ny * -0.52 + nz * 0.63, 0.0, 1.0)
            relief = lerp(0.68, 1.22, shade)

            if m == 0:
                # Ocean bathymetry with crisp editorial shelves
                if e >= -180.0:
                    col = lerp3(OCEAN_MID, OCEAN_SHELF, smoothstep(-180.0, -10.0, e))
                elif e >= -2400.0:
                    col = lerp3(OCEAN_DEEP, OCEAN_MID, smoothstep(-2400.0, -180.0, e))
                else:
                    col = lerp3((15, 48, 69), OCEAN_DEEP, smoothstep(-6000.0, -2400.0, e))
                # Subtle ocean trench relief faded out near clamped polar Mercator rim
                polar_fade = 1.0 - smoothstep(79.0, 85.0, abs_lat)
                ocean_rel = lerp(1.0, lerp(0.88, 1.09, shade), polar_fade)
                col = (col[0] * ocean_rel, col[1] * ocean_rel, col[2] * ocean_rel)
                if lat > 79.0:
                    col = lerp3(col, (24, 66, 90), smoothstep(79.0, 86.0, lat))
                if near_coast:
                    col = lerp3(col, OCEAN_COAST, 0.62)
            elif m == 2:
                col = LAKE_COL
            else:
                # Smooth continuous latitude biome palette (zero horizontal seams!)
                el_pos = max(0.0, e)
                pn = pseudo_noise(lon, lat)
                col = lerp3(LAND_TROPICAL, LAND_TEMPERATE, smoothstep(8.0, 24.0, abs_lat))
                col = lerp3(col, LAND_MEADOW, smoothstep(22.0, 46.0, abs_lat) * 0.42)
                col = lerp3(col, LAND_BOREAL, smoothstep(46.0, 62.0, abs_lat) * 0.85)
                col = lerp3(col, LAND_TUNDRA, smoothstep(62.0, 74.0, abs_lat))

                # Real major arid belts (Sahara/Sahel/Arabia/Gobi/SW US/Outback)
                sahara = smoothstep(11.0, 19.0, lat) * (1.0 - smoothstep(29.0, 36.0, lat)) * smoothstep(-18.0, -8.0, lon) * (1.0 - smoothstep(55.0, 66.0, lon))
                arabia = smoothstep(12.0, 19.0, lat) * (1.0 - smoothstep(29.0, 35.0, lat)) * smoothstep(34.0, 41.0, lon) * (1.0 - smoothstep(58.0, 65.0, lon))
                gobi = smoothstep(36.0, 41.0, lat) * (1.0 - smoothstep(46.0, 52.0, lat)) * smoothstep(74.0, 86.0, lon) * (1.0 - smoothstep(110.0, 120.0, lon))
                outback = smoothstep(-33.0, -25.0, lat) * (1.0 - smoothstep(-19.0, -14.0, lat)) * smoothstep(113.0, 122.0, lon) * (1.0 - smoothstep(139.0, 147.0, lon))
                sw_us = smoothstep(22.0, 29.0, lat) * (1.0 - smoothstep(36.0, 41.0, lat)) * smoothstep(-118.0, -111.0, lon) * (1.0 - smoothstep(-103.0, -99.0, lon))
                arid = clamp(max(sahara, arabia, gobi * 0.82, outback * 0.82, sw_us * 0.68), 0.0, 1.0)
                if arid > 0.0:
                    desert_tone = lerp3(LAND_SAVANNA, LAND_DESERT, clamp(0.5 + pn * 0.4, 0.0, 1.0))
                    col = lerp3(col, desert_tone, arid * 0.82)

                # Foothills, rock ridges, and alpine snow peaks from real elevation
                col = lerp3(col, LAND_MEADOW, smoothstep(250.0, 1100.0, el_pos) * 0.22)
                col = lerp3(col, LAND_ROCK, smoothstep(1300.0, 3200.0, el_pos) * 0.78)
                col = lerp3(col, LAND_SNOW, smoothstep(3300.0, 4800.0, el_pos))

                # Smooth natural Greenland & Antarctica ice sheets (no vertical bounding-box seam!)
                gl_mask = (
                    smoothstep(59.0, 65.0, lat)
                    * (1.0 - smoothstep(83.0, 86.0, lat))
                    * smoothstep(-76.0, -56.0, lon)
                    * (1.0 - smoothstep(-22.0, -10.0, lon))
                    * smoothstep(100.0, 520.0, el_pos)
                )
                ant_mask = smoothstep(-62.0, -68.0, lat)
                col = lerp3(col, LAND_SNOW, clamp(max(gl_mask * 0.92, ant_mask * 0.94), 0.0, 1.0))

                # Apply directional NW relief hillshade (soften above polar Mercator clamp)
                land_rel = lerp(1.0, relief, 1.0 - smoothstep(81.0, 85.0, abs_lat))
                col = (col[0] * land_rel, col[1] * land_rel, col[2] * land_rel)

                if rivers[idx]:
                    col = lerp3(col, RIVER_COL, 0.82)
                if borders[idx]:
                    col = lerp3(col, BORDER_COL, 0.48)
                if is_coast:
                    col = lerp3(col, COAST_INK, 0.72)

            atlas_rows.append(int(clamp(col[0], 0, 255)))
            atlas_rows.append(int(clamp(col[1], 0, 255)))
            atlas_rows.append(int(clamp(col[2], 0, 255)))

    atlas_path = os.path.join(OUT_ASSETS, "earth_atlas.png")
    encode_png(atlas_path, W, H, 2, bytes(atlas_rows))
    print(f"Wrote {atlas_path} ({os.path.getsize(atlas_path):,} bytes)")

    print("Writing compact earth_height.png (1024x512)...")
    h_rows = bytearray()
    for hy in range(HH):
        sy = hy * 2
        h_rows.append(0)
        for hx in range(HW):
            sx = hx * 2
            idx = sy * W + sx
            m = mask[idx]
            e = elev[idx]
            if m == 1:
                v = 128.0 + clamp(e, 0.0, 6200.0) / 6200.0 * 127.0
            else:
                v = 116.0 - clamp(-e, 0.0, 6000.0) / 6000.0 * 116.0
            h_rows.append(int(clamp(v, 0, 255)))
    height_path = os.path.join(OUT_ASSETS, "earth_height.png")
    encode_png(height_path, HW, HH, 0, bytes(h_rows))
    print(f"Wrote {height_path} ({os.path.getsize(height_path):,} bytes)")

    write_cities_rs()


if __name__ == "__main__":
    main()
