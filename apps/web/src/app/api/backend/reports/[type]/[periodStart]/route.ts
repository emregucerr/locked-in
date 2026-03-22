import { proxyBackend } from "@/app/api/backend/_shared";

export async function GET(
  req: Request,
  { params }: { params: Promise<{ type: string; periodStart: string }> }
) {
  const { type, periodStart } = await params;
  return proxyBackend(req, `/reports/${encodeURIComponent(type)}/${encodeURIComponent(periodStart)}`);
}
