import { redirect } from "react-router";
import { getProfile, getSession } from "~/lib/api";

export async function clientLoader() {
  if (!getSession()) throw redirect("/login");
  const me = await getProfile();
  throw redirect(`/accounts/${me.account_id}/conversations`);
}

export default function Index() {
  return null;
}
