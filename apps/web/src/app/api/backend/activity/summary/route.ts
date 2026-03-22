import { proxyBackend, withQuery } from "@/app/api/backend/_shared";

export async function GET(req: Request) {
  return proxyBackend(req, withQuery(req, "/activity/summary"));
}
