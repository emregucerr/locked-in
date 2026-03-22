import { auth } from "@clerk/nextjs/server";

export default async function WhoAmI() {
  const { userId, orgId, orgRole } = await auth();

  return (
    <div className="row">
      <div>
        <div className="muted">Clerk userId</div>
        <pre>{userId ?? "<none>"}</pre>
      </div>
      <div>
        <div className="muted">Clerk orgId</div>
        <pre>{orgId ?? "<none>"}</pre>
      </div>
      <div>
        <div className="muted">Clerk orgRole</div>
        <pre>{orgRole ?? "<none>"}</pre>
      </div>
      <p className="muted">
        The Rust backend (when DEV_AUTH_BYPASS=false) expects your JWT to carry
        org context (org_id/org_role). If you see orgId/orgRole as &lt;none&gt;,
        you will need to configure Clerk token claims for organizations.
      </p>
    </div>
  );
}

