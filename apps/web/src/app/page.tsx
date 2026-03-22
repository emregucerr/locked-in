import { SignInButton, SignUpButton, SignedIn, SignedOut } from "@clerk/nextjs";

import ProductivityTracker from "@/app/_components/ProductivityTracker";

export default function Page() {
  return (
    <>
      <SignedIn>
        <ProductivityTracker />
      </SignedIn>
      <SignedOut>
        <main className="marketing-shell">
          <section className="marketing-panel panel">
            <p className="eyebrow">Locked In</p>
            <h1>Productivity reports with real activity fallback.</h1>
            <p className="subtle">
              Sign in to inspect daily, weekly, and monthly focus trends from stored reports and raw logs.
            </p>
            <div className="marketing-actions">
              <SignInButton>
                <button type="button" className="primary-button">Sign in</button>
              </SignInButton>
              <SignUpButton>
                <button type="button" className="secondary-button">Create account</button>
              </SignUpButton>
            </div>
          </section>
        </main>
      </SignedOut>
    </>
  );
}
