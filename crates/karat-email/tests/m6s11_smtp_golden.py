"""Golden smtplib error texts for `m6s11_smtp.rs`, run with the Python of the oracle image:

docker run --rm -i --network none -v "$PWD/crates/karat-email/tests/m6s11_tls/certs.json:/certs.json:ro" \
    --entrypoint /home/frappe/frappe-bench/env/bin/python karat-oracle:v16.63.1 - \
    < crates/karat-email/tests/m6s11_smtp_golden.py > crates/karat-email/tests/m6s11_smtp_golden.json

Each case = the replies of a fake server per command. "CLOSE" at the end cuts the connection, "RESET" cuts it with an
RST, "HANG" does not answer, "LONG" = a 250 line that is too long. A list = replies in order, with one client line read
between them. "latin1" = the replies are written as Latin-1. "ssl" = TLS from the moment the connection is opened.

`lines` = the lines that the client sends until `sendmail` ends or fails, without the email content: the command name
(`mail FROM:`) is put in upper case and the host name in EHLO is dropped.
"""

import json
import os
import smtplib
import socket
import socketserver
import ssl
import struct
import sys
import tempfile
import threading
import time

PLAIN = "250-uji\r\n250 AUTH PLAIN"
BOTH = "250-uji\r\n250 AUTH LOGIN PLAIN"
LOGIN = "250-uji\r\n250 AUTH LOGIN"
OLD = "250-uji\r\n250 AUTH=LOGIN PLAIN"
CASES = [
	("greeting rejected", {"greeting": "554 5.7.1 pergi"}),
	("greeting disconnected", {"greeting": "CLOSE"}),
	("greeting silent", {"greeting": "HANG"}),
	("STARTTLS not offered", {"tls": True}),
	("AUTH not offered", {"EHLO": "250 uji", "auth": True}),
	("password rejected", {"EHLO": PLAIN, "auth": True, "AUTH PLAIN": "535 5.7.8 salah"}),
	("password rejected by both mechanisms", {"EHLO": BOTH, "auth": True, "AUTH PLAIN": "535 satu", "AUTH LOGIN": "535 dua"}),
	("login through LOGIN", {"EHLO": BOTH, "auth": True, "AUTH PLAIN": "504 tidak", "AUTH LOGIN": "235 ok"}),
	("password rejected with 421", {"EHLO": PLAIN, "auth": True, "AUTH PLAIN": "421 sibuk"}),
	("AUTH disconnected", {"EHLO": PLAIN, "auth": True, "AUTH PLAIN": "CLOSE"}),
	("sent", {}),
	("recipient 251", {"RCPT": "251 diteruskan"}),
	("sender rejected", {"MAIL": "550 5.1.0 pengirim"}),
	("sender disconnected", {"MAIL": "CLOSE"}),
	("recipient rejected", {"RCPT": "550 5.1.1 tidak ada"}),
	("recipient deferred", {"RCPT": "452 4.2.2 penuh"}),
	("recipient rejected with 421", {"RCPT": "421 4.7.0 terlalu banyak"}),
	("quotes in the reply", {"RCPT": "550 can't \"do\" it\\"}),
	("non-ASCII character", {"RCPT": "550 tidak é"}),
	("DATA rejected", {"DATA": "554 5.5.1 jangan"}),
	("content rejected", {".": "552 5.3.4 terlalu besar"}),
	("content disconnected", {".": "CLOSE"}),
	("greeting without a code", {"greeting": "halo dunia"}),
	("greeting reset", {"greeting": "RESET"}),
	("recipient rejected, Latin-1 reply", {"latin1": True, "RCPT": "550 tidak dikenal: é"}),
	("sent, Latin-1 reply", {"latin1": True, ".": "250 diterima é"}),
	("password rejected, Latin-1 reply", {"latin1": True, "EHLO": PLAIN, "auth": True, "AUTH PLAIN": "535 ditolak é"}),
	("multi-line reply", {"RCPT": "550-5.1.1 satu \r\n550-\r\n550 5.1.1 dua"}),
	("reply cut off in the middle", {"RCPT": "550-5.1.1 satu\r\nCLOSE"}),
	("reply without a line ending", {"RCPT": "550 5.1.1 satuCLOSE"}),
	("reply without a code", {"RCPT": "apa ini"}),
	("reply too long", {"RCPT": "LONG"}),
	("content reset", {".": "RESET"}),
	("old-style AUTH", {"EHLO": OLD, "auth": True, "AUTH PLAIN": "235 ok"}),
	("old-style AUTH rejected", {"EHLO": OLD, "auth": True, "AUTH PLAIN": "535 satu", "AUTH LOGIN": "535 dua"}),
	("PLAIN rejected with 421, LOGIN tried", {"EHLO": BOTH, "auth": True, "AUTH PLAIN": "421 satu", "AUTH LOGIN": "535 dua"}),
	("PLAIN with challenges", {"EHLO": PLAIN, "auth": True, "AUTH PLAIN": ["334 ", "334 lagi", "235 ok"]}),
	("LOGIN with two challenges", {"EHLO": LOGIN, "auth": True, "AUTH LOGIN": ["334 VXNlcm5hbWU6", "334 UGFzc3dvcmQ6", "235 ok"]}),
	("endless challenges", {"EHLO": PLAIN, "auth": True, "AUTH PLAIN": ["334 "] * 7}),
	("accepted after the fifth challenge", {"EHLO": PLAIN, "auth": True, "AUTH PLAIN": ["334 "] * 5 + ["235 ok"]}),
	("STARTTLS rejected", {"EHLO": "250-uji\r\n250 STARTTLS", "tls": True, "STARTTLS": "454 4.7.0 nanti"}),
	("STARTTLS unknown", {"EHLO": "250-uji\r\n250 STARTTLS", "tls": True, "STARTTLS": "502 5.5.2 apa"}),
	("TLS greeting silent", {"ssl": True, "greeting": "HANG"}),
	("TLS reply silent", {"ssl": True, "RCPT": "HANG"}),
]
TLS = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
with open("/certs.json") as certs, tempfile.NamedTemporaryFile("w") as pem:
	certs = json.load(certs)
	pem.write(certs["valid"] + certs["key"])
	pem.flush()
	TLS.load_cert_chain(pem.name)


class Handler(socketserver.StreamRequestHandler):
	def setup(self):
		if self.server.script.get("ssl"):
			self.request = TLS.wrap_socket(self.request, server_side=True)
		super().setup()

	def line(self):
		line = self.rfile.readline()
		if line:
			self.server.lines.append(line.decode().removesuffix("\r\n"))
		return line

	def handle(self):
		script = self.server.script
		if not self.reply(script.get("greeting", "220 uji")):
			return
		while line := self.line():
			verb = line.split()[0].upper().decode()
			head, colon, rest = self.server.lines[-1].partition(":" if verb in ("MAIL", "RCPT") else " ")
			self.server.lines[-1] = verb if verb == "EHLO" else head.upper() + colon + rest
			if verb == "AUTH":
				verb = "AUTH " + line.split()[1].upper().decode()
			if verb == "AUTH LOGIN" and not isinstance(script.get(verb), list):
				if len(line.split()) == 2:
					self.reply("334 VXNlcm5hbWU6")
					self.line()
				self.reply("334 UGFzc3dvcmQ6")
				self.line()
			if not self.reply(script.get(verb, "354 lanjut" if verb == "DATA" else "250 ok")):
				return
			if verb == "DATA" and "DATA" not in script:
				while self.rfile.readline() != b".\r\n":
					pass
				if not self.reply(script.get(".", "250 ok")):
					return

	def reply(self, text):
		if isinstance(text, list):
			for i, one in enumerate(text):
				# An empty line = the client stops answering.
				if i and not self.line():
					return False
				self.reply(one)
			return True
		if text == "HANG":
			self.rfile.read()
		if text == "RESET":
			# An RST that arrives before the client has finished connecting makes its connect fail, not the read of the reply.
			time.sleep(0.2)
			self.connection.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
			# socketserver calls shutdown() first, which sends a FIN, not an RST.
			os.close(self.connection.detach())
		if text in ("HANG", "RESET"):
			return False
		end = not text.endswith("CLOSE")
		if text == "LONG":
			text = "250 " + "x" * 9000
		data = text.removesuffix("CLOSE").encode("latin-1" if self.server.script.get("latin1") else "utf-8")
		self.wfile.write(data + (b"\r\n" if end else b""))
		return end


def run(script):
	server = socketserver.TCPServer(("127.0.0.1", 0), Handler)
	server.script = script
	server.lines = []
	threading.Thread(target=server.handle_request, daemon=True).start()
	smtp = None
	error = None
	try:
		client = smtplib.SMTP_SSL if script.get("ssl") else smtplib.SMTP
		smtp = client(*server.server_address, timeout=1)
		if script.get("tls"):
			smtp.ehlo()
			smtp.starttls()
		if script.get("auth"):
			smtp.login("user", "sandi-uji")
		smtp.sendmail("a@contoh.id", "b@contoh.id", "Subject: x\r\n\r\nisi\r\n")
	except smtplib.SMTPException as e:
		error = f"{type(e).__module__}.{type(e).__name__}: {e}"
	lines = list(server.lines)
	alive = False
	if smtp:
		try:
			alive = smtp.noop()[0] == 250
		except Exception:
			pass
		smtp.close()
	server.server_close()
	return {"error": error, "alive": alive, "lines": lines}


out = [{"name": name, "script": script, **run(script)} for name, script in CASES]
json.dump(out, sys.stdout, indent=1, ensure_ascii=False)
print()
