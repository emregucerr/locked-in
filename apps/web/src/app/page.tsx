import { auth } from "@clerk/nextjs/server";

import Chat from "@/app/_components/Chat";
import LandingPage from "@/app/_components/LandingPage";

export default async function Page() {
  const { userId } = await auth();

  if (!userId) {
    return <LandingPage />;
  }

  return <Chat />;
}
