import { clerkMiddleware, createRouteMatcher } from "@clerk/nextjs/server";
import { NextResponse } from "next/server";

const isPublicRoute = createRouteMatcher(["/", "/sign-in(.*)", "/sign-up(.*)", "/api/reports/preview"]);

export default clerkMiddleware(async (auth, req) => {
  // Let Next.js serve static assets without Clerk interference
  if (req.nextUrl.pathname.startsWith("/_next/")) {
    return NextResponse.next();
  }

  if (isPublicRoute(req)) return;

  const session = await auth.protect();

  if (!session.orgId) {
    const signInUrl = new URL("/sign-in", req.url);
    return NextResponse.redirect(signInUrl);
  }
});

export const config = {
  matcher: [
    "/((?!_next/static|_next/image|favicon\\.ico|sitemap\\.xml|robots\\.txt|.*\\.(?:html?|css|js(?!on)|jpe?g|webp|png|gif|svg|ttf|woff2?|ico|csv|docx?|xlsx?|zip|webmanifest)).*)",
    "/(api|trpc)(.*)"
  ]
};
