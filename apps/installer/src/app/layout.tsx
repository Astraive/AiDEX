import type { Metadata } from "next";
import "@aidex/ui/styles.css";

export const metadata: Metadata = {
  title: "AiDEX Setup",
  description: "Install AiDEX on a USB drive or on this computer.",
};

export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}
