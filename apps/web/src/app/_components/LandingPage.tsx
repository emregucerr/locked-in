import Link from "next/link";

/* ─── Placeholder illustration component ─── */
function Illustration({ label, className = "" }: { label: string; className?: string }) {
  return (
    <div className={`flex items-center justify-center bg-[#FFF4ED] rounded-2xl text-[#E8722A] text-sm font-medium ${className}`}>
      <span className="opacity-60 text-center px-4">{label}</span>
    </div>
  );
}

/* ─── Reusable section wrapper ─── */
function Section({ children, className = "", id }: { children: React.ReactNode; className?: string; id?: string }) {
  return (
    <section id={id} className={`px-6 md:px-12 lg:px-20 ${className}`}>
      <div className="max-w-[1200px] mx-auto">{children}</div>
    </section>
  );
}

/* ─── Integration logos (grayscale placeholders) ─── */
const integrations = ["Slack", "GitHub", "Jira", "Linear", "Notion", "Figma", "Google Workspace", "VS Code"];
const logoBarCompanies = ["Vercel", "Linear", "Notion", "Supabase", "Railway", "Resend"];

export default function LandingPage() {
  return (
    <div className="min-h-screen bg-white text-[#1A1A1A]" style={{ fontFamily: "'Inter', -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif" }}>
      {/* ── Nav ── */}
      <nav className="flex items-center justify-between px-6 md:px-12 lg:px-20 py-4 max-w-[1200px] mx-auto">
        <div className="flex items-center gap-2">
          <div className="w-7 h-7 rounded-full bg-[#E8722A]" />
          <span className="font-semibold text-lg tracking-tight">Tangerine</span>
        </div>
        <div className="hidden md:flex items-center gap-8 text-sm text-[#6e6e78]">
          <a href="#features" className="hover:text-[#1A1A1A] transition-colors">Features</a>
          <a href="#founder-mode" className="hover:text-[#1A1A1A] transition-colors">Founder Mode</a>
          <a href="#integrations" className="hover:text-[#1A1A1A] transition-colors">Integrations</a>
          <a href="#how-it-works" className="hover:text-[#1A1A1A] transition-colors">How It Works</a>
        </div>
        <div className="flex items-center gap-3">
          <Link href="/sign-in" className="text-sm text-[#6e6e78] hover:text-[#1A1A1A] transition-colors">
            Log in
          </Link>
          <Link
            href="/sign-up"
            className="text-sm font-medium bg-[#E8722A] text-white px-4 py-2 rounded-lg hover:opacity-90 transition-opacity"
          >
            Request Early Access
          </Link>
        </div>
      </nav>

      {/* ── Section 1: Hero ── */}
      <Section className="pt-16 pb-20 md:pt-24 md:pb-28">
        <div className="grid md:grid-cols-2 gap-12 items-center">
          <div>
            <h1 className="text-4xl md:text-5xl lg:text-6xl font-bold tracking-tight leading-[1.08] mb-6">
              Know what&apos;s actually happening.
            </h1>
            <p className="text-lg text-[#6e6e78] leading-relaxed mb-8 max-w-lg">
              Tangerine is a desktop app that gives founders and managers real-time visibility into how their team works. AI-generated dashboards, no status meetings.
            </p>
            <div className="flex items-center gap-4">
              <Link
                href="/sign-up"
                className="inline-flex items-center font-semibold bg-[#E8722A] text-white px-6 py-3 rounded-lg hover:opacity-90 transition-opacity text-sm"
              >
                Request Early Access
              </Link>
              <a href="#how-it-works" className="text-sm font-medium text-[#E8722A] hover:underline">
                Watch Demo &rsaquo;
              </a>
            </div>
          </div>
          <div className="relative">
            <div className="bg-[#FFF4ED] rounded-3xl p-6 md:p-8">
              {/* Product screenshot mockup */}
              <div className="bg-[#1A1A1A] rounded-2xl p-5 shadow-2xl">
                {/* Dashboard header */}
                <div className="flex items-center justify-between mb-4">
                  <div className="flex items-center gap-2">
                    <div className="w-3 h-3 rounded-full bg-[#E8722A]" />
                    <span className="text-white/80 text-xs font-medium">Team Dashboard</span>
                  </div>
                  <span className="text-white/40 text-xs">This week</span>
                </div>
                {/* Heatmap rows */}
                {["Alice", "Bob", "Carol", "Dan", "Eve"].map((name, i) => (
                  <div key={name} className="flex items-center gap-2 mb-1.5">
                    <span className="text-white/50 text-[10px] w-10 shrink-0">{name}</span>
                    <div className="flex gap-0.5 flex-1">
                      {Array.from({ length: 5 }, (_, j) => {
                        const opacity = [0.3, 0.5, 0.7, 0.9, 1.0][(i + j) % 5];
                        return (
                          <div
                            key={j}
                            className="h-5 flex-1 rounded-sm"
                            style={{ backgroundColor: `rgba(232, 114, 42, ${opacity})` }}
                          />
                        );
                      })}
                    </div>
                  </div>
                ))}
                {/* AI insight card */}
                <div className="mt-4 bg-white/5 border border-white/10 rounded-lg p-3">
                  <p className="text-[10px] text-white/40 mb-1">AI Insight</p>
                  <p className="text-xs text-white/80">Design reviews are the #1 bottleneck this sprint</p>
                </div>
                {/* Project health */}
                <div className="flex gap-3 mt-3">
                  {[
                    { name: "API", color: "#22c55e" },
                    { name: "Mobile", color: "#eab308" },
                    { name: "Infra", color: "#22c55e" },
                  ].map(({ name, color }) => (
                    <div key={name} className="flex items-center gap-1.5">
                      <div className="w-1.5 h-1.5 rounded-full" style={{ backgroundColor: color }} />
                      <span className="text-white/50 text-[10px]">{name}</span>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Logo bar */}
        <div className="mt-20 flex items-center justify-center gap-12 opacity-40">
          {logoBarCompanies.map((company) => (
            <span key={company} className="text-sm font-semibold tracking-wide text-[#1A1A1A]">
              {company}
            </span>
          ))}
        </div>
      </Section>

      {/* ── Section 2: AI Interface Callout ── */}
      <Section className="py-20">
        <div className="bg-[#F7F7F7] rounded-3xl p-10 md:p-16 text-center">
          <h2 className="text-3xl md:text-4xl font-bold tracking-tight mb-8">
            Ask anything about your team
          </h2>
          <div className="max-w-2xl mx-auto">
            <div className="bg-white rounded-2xl border border-[rgba(0,0,0,0.08)] p-4 flex items-center gap-3 shadow-sm mb-6">
              <svg width="20" height="20" viewBox="0 0 24 24" fill="none" className="text-[#E8722A] shrink-0">
                <circle cx="12" cy="12" r="10" stroke="currentColor" strokeWidth="1.5" />
                <path d="M8 12h8M12 8v8" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
              </svg>
              <span className="text-[#6e6e78] text-sm text-left">
                Ask Tangerine... <span className="italic">&quot;Why is the backend team behind this week?&quot;</span>
              </span>
            </div>
            <div className="flex flex-wrap gap-2 justify-center">
              {[
                "Who's blocked right now?",
                "Summarize last week for me",
                "Compare Q1 vs Q2 velocity",
              ].map((query) => (
                <span
                  key={query}
                  className="bg-white border border-[rgba(0,0,0,0.08)] text-[#1A1A1A] text-xs font-medium px-4 py-2 rounded-full"
                >
                  {query}
                </span>
              ))}
            </div>
          </div>
        </div>
      </Section>

      {/* ── Section 3: Two Perspectives ── */}
      <Section className="py-20" id="features">
        <div className="text-center mb-12">
          <h2 className="text-3xl md:text-4xl font-bold tracking-tight mb-4">
            High performance starts here.
          </h2>
          <p className="text-[#6e6e78] text-lg max-w-2xl mx-auto">
            By bringing best-in-class People and AI tools together, Tangerine unlocks your team&apos;s potential &mdash; helping employees grow, managers lead, and companies succeed.
          </p>
        </div>
        <div className="grid md:grid-cols-2 gap-6">
          {/* Individual View */}
          <div className="bg-white border border-[rgba(0,0,0,0.08)] rounded-2xl overflow-hidden">
            <Illustration label="Focused engineer with dual monitors, data visualizations, and a tangerine on her desk" className="h-56 md:h-64 rounded-none rounded-t-2xl" />
            <div className="p-8">
              <h3 className="text-2xl font-bold mb-5">Individual View</h3>
              <ul className="space-y-3">
                {["Focus Score", "Bottleneck Detection", "Deep Work Windows", "Goal Progress", "Daily Digest"].map((item) => (
                  <li key={item} className="flex items-center gap-3 text-[15px]">
                    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" className="text-[#E8722A] shrink-0">
                      <path d="M20 6L9 17l-5-5" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                    </svg>
                    {item}
                  </li>
                ))}
              </ul>
              <p className="text-[#6e6e78] text-sm mt-6">
                Understand your own work patterns. Protect your flow.
              </p>
            </div>
          </div>
          {/* Manager View */}
          <div className="bg-white border border-[rgba(0,0,0,0.08)] rounded-2xl overflow-hidden">
            <Illustration label="Engineering manager in front of a floating team dashboard with project indicators" className="h-56 md:h-64 rounded-none rounded-t-2xl" />
            <div className="p-8">
              <h3 className="text-2xl font-bold mb-5">Manager View</h3>
              <ul className="space-y-3">
                {["Team Activity Heatmaps", "AI Performance Briefs", "Project Risk Signals", "1:1 Prep Notes", "Engagement Trends"].map((item) => (
                  <li key={item} className="flex items-center gap-3 text-[15px]">
                    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" className="text-[#E8722A] shrink-0">
                      <path d="M20 6L9 17l-5-5" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                    </svg>
                    {item}
                  </li>
                ))}
              </ul>
              <p className="text-[#6e6e78] text-sm mt-6">
                See the full picture without asking for updates.
              </p>
            </div>
          </div>
        </div>
      </Section>

      {/* ── Section 4: Founder Mode (Dark) ── */}
      <Section className="py-20" id="founder-mode">
        <div className="bg-[#1A1A1A] rounded-3xl p-10 md:p-16 text-white">
          <div className="grid md:grid-cols-2 gap-12 items-center">
            <div>
              <h2 className="text-3xl md:text-4xl font-bold tracking-tight mb-6">
                Founder Mode
              </h2>
              <p className="text-white/70 leading-relaxed mb-6">
                Paul Graham wrote that the best founders stay dangerously close to the details. But past 15 people, that becomes impossible &mdash; unless you have the right tool.
              </p>
              <p className="text-white/70 leading-relaxed mb-8">
                Tangerine gives you the same granular awareness you had at five people. Every project, every bottleneck, every quiet win. No surveillance. No micromanagement. Just clarity.
              </p>
              <Link
                href="/sign-up"
                className="inline-flex items-center font-semibold bg-[#E8722A] text-white px-6 py-3 rounded-lg hover:opacity-90 transition-opacity text-sm"
              >
                Enter Founder Mode &rarr;
              </Link>
            </div>
            <div>
              <Illustration label="Paul Graham looking at a glowing orange holographic dashboard" className="h-64 md:h-80 bg-white/5 border border-white/10" />
              {/* Founder Digest mockup */}
              <div className="mt-4 bg-white/5 border border-white/10 rounded-xl p-4">
                <div className="flex items-center gap-2 mb-3">
                  <div className="w-2 h-2 rounded-full bg-[#E8722A]" />
                  <span className="text-white/60 text-xs font-medium">Founder Digest &mdash; Today</span>
                </div>
                <div className="space-y-2">
                  <div className="flex items-center gap-2">
                    <div className="w-1.5 h-1.5 rounded-full bg-[#22c55e]" />
                    <span className="text-white/70 text-xs">Backend API &mdash; on track</span>
                  </div>
                  <div className="flex items-center gap-2">
                    <div className="w-1.5 h-1.5 rounded-full bg-[#ef4444]" />
                    <span className="text-white/70 text-xs">Mobile app launch likely delayed 4 days &mdash; blocked on API review</span>
                  </div>
                  <div className="flex items-center gap-2">
                    <div className="w-1.5 h-1.5 rounded-full bg-[#22c55e]" />
                    <span className="text-white/70 text-xs">Design system v2 &mdash; shipped ahead of schedule</span>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </Section>

      {/* ── Section 5: Use Cases ── */}
      <Section className="py-20">
        <div className="text-center mb-12">
          <h2 className="text-3xl md:text-4xl font-bold tracking-tight">
            Built to power your entire workplace
          </h2>
        </div>
        <div className="grid sm:grid-cols-2 lg:grid-cols-4 gap-6">
          {[
            {
              title: "Productivity Tracking",
              desc: "Automatic activity classification. No timesheets. See where hours actually go across your whole team.",
              illustration: "A clock melting into a colorful bar chart with small figures climbing the bars",
            },
            {
              title: "Performance Reviews",
              desc: "AI drafts review summaries from real work data. Evidence-based, not memory-based.",
              illustration: "Two people sitting across from each other, one holding a glowing document with data charts",
            },
            {
              title: "OKR Tracking",
              desc: "Goals connected to actual daily work. See which objectives are moving and which are stuck.",
              illustration: "A bullseye target with colorful progress bars radiating outward like rays",
            },
            {
              title: "Team Health",
              desc: "Spot burnout patterns and engagement dips early. Understand your team without running another survey.",
              illustration: "A diverse team of five with faint heartbeat/pulse line graphics floating above them",
            },
          ].map(({ title, desc, illustration }) => (
            <div key={title} className="bg-white border border-[rgba(0,0,0,0.08)] rounded-2xl overflow-hidden">
              <Illustration label={illustration} className="h-44 rounded-none" />
              <div className="p-6">
                <h3 className="font-bold text-base mb-2">{title}</h3>
                <p className="text-[#6e6e78] text-sm leading-relaxed">{desc}</p>
              </div>
            </div>
          ))}
        </div>
      </Section>

      {/* ── Section 6: Integrations ── */}
      <Section className="py-20" id="integrations">
        <div className="text-center mb-12">
          <h2 className="text-3xl md:text-4xl font-bold tracking-tight mb-4">
            Plugs into your stack
          </h2>
          <p className="text-[#6e6e78] text-lg max-w-2xl mx-auto">
            Slack, GitHub, Jira, Linear, Notion, Figma, Google Workspace, VS Code. No behavior change required &mdash; context flows in automatically.
          </p>
        </div>
        <div className="relative flex items-center justify-center py-12">
          {/* Central logo */}
          <div className="w-16 h-16 rounded-2xl bg-[#E8722A] flex items-center justify-center shadow-lg z-10">
            <div className="w-8 h-8 rounded-full bg-white/90" />
          </div>
          {/* Orbiting logos */}
          <div className="absolute inset-0 flex items-center justify-center">
            {integrations.map((name, i) => {
              const angle = (i / integrations.length) * 2 * Math.PI - Math.PI / 2;
              const radius = 140;
              const x = Math.cos(angle) * radius;
              const y = Math.sin(angle) * radius;
              return (
                <div
                  key={name}
                  className="absolute w-12 h-12 rounded-xl bg-[#F7F7F7] border border-[rgba(0,0,0,0.06)] flex items-center justify-center shadow-sm"
                  style={{ transform: `translate(${x}px, ${y}px)` }}
                >
                  <span className="text-[9px] font-semibold text-[#6e6e78] text-center leading-tight">{name}</span>
                </div>
              );
            })}
          </div>
          {/* Spacer for the orbital layout */}
          <div className="w-[340px] h-[340px]" />
        </div>
      </Section>

      {/* ── Section 7: How It Works ── */}
      <Section className="py-20 bg-[#F7F7F7]" id="how-it-works">
        <div className="text-center mb-16">
          <h2 className="text-3xl md:text-4xl font-bold tracking-tight">
            How it works
          </h2>
        </div>
        <div className="grid md:grid-cols-3 gap-10">
          {[
            {
              step: "1",
              title: "Install",
              desc: "Your team downloads the Tangerine desktop app. Takes two minutes.",
            },
            {
              step: "2",
              title: "Work normally",
              desc: "Tangerine classifies activity in the background. No input needed.",
            },
            {
              step: "3",
              title: "See everything",
              desc: "AI-generated dashboards and digests surface what matters — daily.",
            },
          ].map(({ step, title, desc }) => (
            <div key={step} className="text-center">
              <div className="w-12 h-12 rounded-full bg-[#E8722A] text-white flex items-center justify-center text-lg font-bold mx-auto mb-5">
                {step}
              </div>
              <h3 className="font-bold text-xl mb-2">{title}</h3>
              <p className="text-[#6e6e78] text-sm leading-relaxed max-w-xs mx-auto">{desc}</p>
            </div>
          ))}
        </div>
        {/* Horizontal banner illustration */}
        <Illustration
          label="Three scenes: person clicking install, person working while data flows upward, manager viewing a glowing dashboard"
          className="h-48 mt-16 rounded-2xl"
        />
      </Section>

      {/* ── Section 8: Resources ── */}
      <Section className="py-20">
        <div className="text-center mb-12">
          <h2 className="text-3xl md:text-4xl font-bold tracking-tight">
            Excellent teams deserve excellent resources
          </h2>
        </div>
        <div className="grid sm:grid-cols-2 lg:grid-cols-4 gap-6">
          {[
            { title: "Blog", desc: "Writing on visibility, founder mode, and how teams actually work." },
            { title: "Community", desc: "Operators sharing what they've learned scaling teams." },
            { title: "Playbooks", desc: "Templates for performance cycles, OKRs, and review rollouts." },
            { title: "Changelog", desc: "What's new in Tangerine." },
          ].map(({ title, desc }) => (
            <div key={title} className="bg-[#F7F7F7] rounded-2xl p-6 hover:bg-[#F0F0F0] transition-colors cursor-pointer group">
              <h3 className="font-bold text-base mb-2 group-hover:text-[#E8722A] transition-colors">{title} &rsaquo;</h3>
              <p className="text-[#6e6e78] text-sm leading-relaxed">{desc}</p>
            </div>
          ))}
        </div>
      </Section>

      {/* ── Section 9: Final CTA ── */}
      <Section className="py-24 md:py-32">
        <div className="text-center">
          <h2 className="text-3xl md:text-4xl lg:text-5xl font-bold tracking-tight mb-8 max-w-2xl mx-auto">
            You shouldn&apos;t need a meeting to know what&apos;s going on.
          </h2>
          <div className="flex items-center justify-center gap-4">
            <Link
              href="/sign-up"
              className="inline-flex items-center font-semibold bg-[#E8722A] text-white px-6 py-3 rounded-lg hover:opacity-90 transition-opacity text-sm"
            >
              Request Early Access
            </Link>
            <a href="#how-it-works" className="text-sm font-medium text-[#6e6e78] hover:text-[#1A1A1A] transition-colors">
              Take a Tour
            </a>
          </div>
        </div>
      </Section>

      {/* ── Footer ── */}
      <footer className="border-t border-[rgba(0,0,0,0.08)] mt-12">
        <Section className="py-16">
          <div className="grid grid-cols-2 md:grid-cols-5 gap-10">
            {/* Platform */}
            <div>
              <h4 className="text-xs font-semibold tracking-widest uppercase text-[#6e6e78] mb-4">Platform</h4>
              <ul className="space-y-2.5 text-sm">
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Desktop App</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">AI Dashboard</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Team Analytics</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Founder Mode</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Integrations</a></li>
              </ul>
            </div>
            {/* Use Cases */}
            <div>
              <h4 className="text-xs font-semibold tracking-widest uppercase text-[#6e6e78] mb-4">Use Cases</h4>
              <ul className="space-y-2.5 text-sm">
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Productivity</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Performance Reviews</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">OKRs</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Team Health</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">1:1 Prep</a></li>
              </ul>
            </div>
            {/* Resources */}
            <div>
              <h4 className="text-xs font-semibold tracking-widest uppercase text-[#6e6e78] mb-4">Resources</h4>
              <ul className="space-y-2.5 text-sm">
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Blog</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Playbooks</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Changelog</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Community</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Support</a></li>
              </ul>
            </div>
            {/* Company */}
            <div>
              <h4 className="text-xs font-semibold tracking-widest uppercase text-[#6e6e78] mb-4">Company</h4>
              <ul className="space-y-2.5 text-sm">
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">About</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Careers</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Pricing</a></li>
              </ul>
            </div>
            {/* Legal */}
            <div>
              <h4 className="text-xs font-semibold tracking-widest uppercase text-[#6e6e78] mb-4">Legal</h4>
              <ul className="space-y-2.5 text-sm">
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Privacy Policy</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Terms of Service</a></li>
                <li><a href="#" className="text-[#1A1A1A] hover:text-[#E8722A] transition-colors">Security</a></li>
              </ul>
            </div>
          </div>
          {/* Bottom bar */}
          <div className="flex items-center justify-between mt-16 pt-6 border-t border-[rgba(0,0,0,0.08)]">
            <div className="flex items-center gap-2">
              <div className="w-5 h-5 rounded-full bg-[#E8722A]" />
              <span className="text-xs text-[#6e6e78]">Tangerine &copy; {new Date().getFullYear()} &mdash; All Rights Reserved.</span>
            </div>
            <div className="flex items-center gap-4">
              {/* Social icons */}
              <a href="#" className="text-[#6e6e78] hover:text-[#1A1A1A] transition-colors">
                <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M18.244 2.25h3.308l-7.227 8.26 8.502 11.24H16.17l-5.214-6.817L4.99 21.75H1.68l7.73-8.835L1.254 2.25H8.08l4.713 6.231zm-1.161 17.52h1.833L7.084 4.126H5.117z" /></svg>
              </a>
              <a href="#" className="text-[#6e6e78] hover:text-[#1A1A1A] transition-colors">
                <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M20.447 20.452h-3.554v-5.569c0-1.328-.027-3.037-1.852-3.037-1.853 0-2.136 1.445-2.136 2.939v5.667H9.351V9h3.414v1.561h.046c.477-.9 1.637-1.85 3.37-1.85 3.601 0 4.267 2.37 4.267 5.455v6.286zM5.337 7.433a2.062 2.062 0 01-2.063-2.065 2.064 2.064 0 112.063 2.065zm1.782 13.019H3.555V9h3.564v11.452zM22.225 0H1.771C.792 0 0 .774 0 1.729v20.542C0 23.227.792 24 1.771 24h20.451C23.2 24 24 23.227 24 22.271V1.729C24 .774 23.2 0 22.222 0h.003z" /></svg>
              </a>
              <a href="#" className="text-[#6e6e78] hover:text-[#1A1A1A] transition-colors">
                <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M23.498 6.186a3.016 3.016 0 00-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 00.502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 002.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 002.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z" /></svg>
              </a>
            </div>
          </div>
        </Section>
      </footer>
    </div>
  );
}
