// The Descargar screen in a plain browser.
import type { ApiError, ErrorCode, LinkItem } from "./api";
import type { Backend } from "./backend";

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const reject = (code: ErrorCode, detail: string) => Promise.reject<never>({ code, detail } satisfies ApiError);
let version: string | null = new URLSearchParams(location.search).has("ready") ? "2026.12.12" : null;
const listeners = new Set<(progress: number) => void>();

function item(n: number, change: Partial<LinkItem> = {}): LinkItem {
  const titles = ["Cómo hacer pan en casa con tres ingredientes", "Atardecer en Cartagena desde las murallas", "Entrevista completa: el futuro de los trenes en Colombia y por qué importa tanto ahora mismo", "Receta de arepas"];
  return { url: `https://www.youtube.com/watch?v=${n}`, index: null, title: titles[n % 4], author: ["Cocina de Ana", "Luis viaja"][n % 2], duration: 40 + n * 217, height: 1080, thumbnail: `mock:${n}`, live: false, ...change };
}

export const mockLinks: Pick<Backend, "linkTools" | "installLinkTools" | "onLinkTools" | "lookLink" | "linkThumbnail"> = {
  linkTools: async () => version,
  async installLinkTools() {
    for (let i = 0; i <= 20; i++) {
      await wait(90);
      for (const listener of listeners) listener(i / 20);
    }
    return (version = "2026.12.12");
  },
  async onLinkTools(cb) {
    listeners.add(cb);
    return () => listeners.delete(cb);
  },
  async lookLink(url) {
    await wait(900);
    if (!/youtu|tiktok|instagram/.test(url)) return reject("linkSite", "not a YouTube, TikTok or Instagram link");
    if (url.includes("privado")) return reject("linkLogin", "Private video");
    if (url.includes("list=")) return { title: "Viajes 2026", list: true, more: false, items: Array.from({ length: 12 }, (_, i) => item(i, { height: null, live: i === 3 })) };
    if (url.includes("instagram")) return { title: "Post", list: true, more: false, items: [1, 2].map((index) => item(index, { url, index, title: "Video by ana", height: 720, duration: null })) };
    return { title: "x", list: false, more: false, items: [item(url.length, { url })] };
  },
  async linkThumbnail(url) {
    await wait(150);
    const hue = Number(url.split(":")[1]) * 47;
    return `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 9"><rect width="16" height="9" fill="hsl(${hue} 45% 55%)"/><circle cx="11" cy="4" r="2" fill="hsl(${hue + 40} 80% 80%)"/><path d="M0 9 5 4l4 3 3-2 4 4Z" fill="hsl(${hue} 50% 25%)"/></svg>`)}`;
  },
};
