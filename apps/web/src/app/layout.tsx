import type { Metadata } from "next";
import { Inter } from "next/font/google";
import {
  ClerkProvider,
  SignedIn,
  SignedOut,
} from "@clerk/nextjs";
import AppChrome from "@/app/_components/AppChrome";
import "./globals.css";

const inter = Inter({ subsets: ["latin"] });

export const metadata: Metadata = {
  title: "Tangerine",
  description: "Real-time visibility into how your team works. AI-generated dashboards, no status meetings."
};

export default function RootLayout({
  children
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <ClerkProvider>
      <html lang="en">
        <body className={inter.className}>
          <div className="app-shell">
            <SignedIn>
              <AppChrome />
            </SignedIn>
            <SignedOut>
              {children}
            </SignedOut>
          </div>
        </body>
      </html>
    </ClerkProvider>
  );
}
