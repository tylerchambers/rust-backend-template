import assert from "node:assert/strict";

export const origin = process.env.PUBLIC_ORIGIN ?? "http://localhost:58039";
export const adminOrigin =
	process.env.ADMIN_ORIGIN ?? "http://admin.localhost:58039";
const mail = process.env.MAILPIT_URL ?? "http://127.0.0.1:58029";
const readMessages = new Set();

async function messagesFor(email, subject) {
	const response = await fetch(`${mail}/api/v1/messages`);
	assert.equal(response.status, 200);
	const { messages } = await response.json();
	return messages.filter(
		(item) =>
			item.Subject === subject && item.To.some((to) => to.Address === email),
	);
}

export async function mailText(email, subject) {
	const deadline = Date.now() + 15000;
	while (Date.now() < deadline) {
		const message = (await messagesFor(email, subject)).find(
			(item) => !readMessages.has(item.ID),
		);
		if (message) {
			readMessages.add(message.ID);
			const content = await fetch(`${mail}/api/v1/message/${message.ID}`);
			assert.equal(content.status, 200);
			return (await content.json()).Text;
		}
		await Bun.sleep(100);
	}
	throw new Error(`Missing captured email: ${subject}`);
}

export async function operatorSignInCode(email, request) {
	const subject = "Platform operator sign-in code";
	// Other test processes use the same bootstrap mailbox; a 202 can precede delivery.
	for (const previous of await messagesFor(email, subject)) {
		readMessages.add(previous.ID);
	}
	await request();
	const text = await mailText(email, subject);
	const code = /Your platform operator sign-in code is: (\d{6})/.exec(
		text,
	)?.[1];
	assert.ok(code, "Missing operator sign-in code");
	return code;
}

export async function signInEmail(email, subject, search = "") {
	const text = await mailText(email, subject);
	const link = /^https?:\/\/\S+/m.exec(text)?.[0];
	assert.ok(link, "The sign-in email must include a link");
	const url = new URL(link);
	assert.equal(url.origin, origin);
	assert.equal(url.pathname, "/sign-in");
	assert.equal(url.search, search);
	assert.ok(/^#[a-f0-9]{64}$/.test(url.hash));
	const code = /^Or enter this code on the sign-in page: ([0-9]{6})\r?$/m.exec(
		text,
	)?.[1];
	assert.ok(code, "The email must include a six-digit sign-in code");
	return { url, code, text };
}
