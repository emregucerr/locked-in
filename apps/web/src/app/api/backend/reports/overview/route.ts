import { proxyBackend } from "@/app/api/backend/_shared";

export async function GET(req: Request) {
  return proxyBackend(req, "/reports/overview");
}
