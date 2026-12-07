import type { Page } from "@playwright/test";

/**
 * Teks yang tak terbaca di layar yang sedang tampil.
 *
 * Untuk setiap elemen yang memuat teks sendiri dan terlihat, ambil warna teksnya dan warna latar
 * efektifnya (latar buram terdekat di leluhurnya, lapisan translusen dicampur ke bawahnya), lalu
 * laporkan yang rasio kontrasnya di bawah `minimum`. Elemen dengan gambar/gradien di belakangnya
 * dilewati: warna efektifnya tak bisa dibaca dari gaya terhitung, dan menebaknya menghasilkan
 * temuan palsu.
 *
 * Inilah yang menangkap kelas cacat tema terang yang tak terlihat di DOM: kelasnya benar, elemennya
 * ada, tetapi teks `text-slate-100` dari tema gelap mendarat di atas latar putih.
 */
export type TeksTakTerbaca = { teks: string; warna: string; latar: string; rasio: number; jalur: string };

export async function teksTakTerbaca(page: Page, minimum = 3): Promise<TeksTakTerbaca[]> {
  return page.evaluate((min) => {
    type RGBA = [number, number, number, number];
    const urai = (s: string): RGBA | null => {
      const m = s.match(/rgba?\(([^)]+)\)/);
      if (!m) return null;
      const p = m[1].split(/[ ,/]+/).filter(Boolean).map(Number);
      return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1];
    };
    const campur = (atas: RGBA, bawah: [number, number, number]): [number, number, number] => [
      atas[0] * atas[3] + bawah[0] * (1 - atas[3]),
      atas[1] * atas[3] + bawah[1] * (1 - atas[3]),
      atas[2] * atas[3] + bawah[2] * (1 - atas[3]),
    ];
    const lum = ([r, g, b]: number[]) => {
      const f = (c: number) => ((c /= 255) <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
      return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
    };
    const rasio = (a: number[], b: number[]) => {
      const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
      return (hi + 0.05) / (lo + 0.05);
    };
    /** Latar efektif: kumpulkan lapisan dari elemen ke atas sampai ada yang buram. null = tak dapat ditentukan. */
    const latar = (el: Element): [number, number, number] | null => {
      const lapisan: RGBA[] = [];
      for (let e: Element | null = el; e; e = e.parentElement) {
        const cs = getComputedStyle(e);
        if (cs.backgroundImage !== "none") return null;
        const w = urai(cs.backgroundColor);
        if (w && w[3] > 0) {
          lapisan.push(w);
          if (w[3] >= 1) break;
        }
      }
      let dasar: [number, number, number] = [255, 255, 255];
      if (!lapisan.some((l) => l[3] >= 1)) {
        const rb = urai(getComputedStyle(document.body).backgroundColor);
        dasar = rb && rb[3] > 0 ? [rb[0], rb[1], rb[2]] : [255, 255, 255];
      }
      for (const l of lapisan.reverse()) dasar = campur(l, dasar);
      return dasar;
    };
    const jalur = (el: Element) => {
      const bagian: string[] = [];
      for (let e: Element | null = el; e && bagian.length < 4; e = e.parentElement) {
        const id = e.getAttribute("data-testid");
        bagian.unshift(id ? `${e.tagName.toLowerCase()}[${id}]` : e.tagName.toLowerCase());
      }
      return bagian.join(" > ");
    };
    const temuan: { teks: string; warna: string; latar: string; rasio: number; jalur: string }[] = [];
    const jalankan = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    const sudah = new Set<Element>();
    for (let n = jalankan.nextNode(); n; n = jalankan.nextNode()) {
      const teks = (n.textContent || "").replace(/\s+/g, " ").trim();
      const el = n.parentElement;
      if (!teks || !el || sudah.has(el)) continue;
      if (["SCRIPT", "STYLE", "NOSCRIPT", "OPTION"].includes(el.tagName)) continue;
      const r = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      if (r.width === 0 || r.height === 0 || cs.visibility === "hidden" || cs.display === "none" || Number(cs.opacity) === 0) continue;
      if (r.bottom < 0 || r.top > innerHeight * 3) continue;
      sudah.add(el);
      // Teks SVG diwarnai `fill`, bukan `color`: nilai di tengah donat berfill putih tetap mewarisi
      // `color` abu-abu halaman, jadi membaca `color` meloloskan teks yang tak terbaca.
      const svg = el.namespaceURI === "http://www.w3.org/2000/svg";
      const fg = urai(svg ? cs.fill : cs.color);
      const bg = latar(el);
      if (!fg || !bg) continue;
      const fgOpak = campur(fg, bg);
      const rs = rasio(fgOpak, bg);
      if (rs < min) {
        temuan.push({
          teks: teks.slice(0, 40),
          warna: `rgb(${fgOpak.map(Math.round).join(",")})`,
          latar: `rgb(${bg.map(Math.round).join(",")})`,
          rasio: Math.round(rs * 100) / 100,
          jalur: jalur(el),
        });
      }
    }
    return temuan;
  }, minimum);
}
