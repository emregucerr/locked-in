import type { Metadata } from "next";
import {
  ClerkProvider,
  SignedIn,
  SignedOut,
} from "@clerk/nextjs";
import AppChrome from "@/app/_components/AppChrome";
import "./globals.css";

export const metadata: Metadata = {
  title: "Locked In Productivity Tracker",
  description: "Operational productivity dashboard for stored reports and raw activity logs"
};

export default function RootLayout({
  children
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <ClerkProvider>
      <html lang="en">
        <body>
          <div className="container">
            <SignedIn>
              <AppChrome>{children}</AppChrome>
            </SignedIn>
            <SignedOut>
              <div className="app-shell-signedout">{children}</div>
            </SignedOut>
          </div>
        </body>
      </html>
    </ClerkProvider>
  );
}
