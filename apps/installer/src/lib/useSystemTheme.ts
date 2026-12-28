import { useEffect } from "react";

/** Setup keeps no settings, so it looks the way the computer does. */
export function useSystemTheme(): void {
  useEffect(() => {
    const light = window.matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      document.documentElement.dataset.theme = light.matches ? "light" : "dark";
    };
    apply();
    light.addEventListener("change", apply);
    return () => light.removeEventListener("change", apply);
  }, []);
}
