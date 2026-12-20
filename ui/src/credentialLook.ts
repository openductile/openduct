// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// How each kind of credential, and each of its fields, is shown: a plain name, a hint, an example, and the choices
// a field takes. The API knows the fields by their own names; people see these.

import type { Family } from "./flow/look";

export type KindLook = { name: string; icon: string; family: Family; blurb: string };

export const KIND_LOOK: Record<string, KindLook> = {
  ai: { name: "AI model", icon: "ai", family: "ai", blurb: "Any model with a chat-completions or messages API" },
  bearer: { name: "Bearer token", icon: "http", family: "call", blurb: "An API that takes Authorization: Bearer" },
  header: { name: "Secret header", icon: "http", family: "call", blurb: "An API that takes a key in a header" },
  basic: { name: "User and password", icon: "http", family: "call", blurb: "An API that takes HTTP basic sign-in" },
  // the http step: more ways to sign in
  query: { name: "Key in the query", icon: "http", family: "call", blurb: "An API that takes its key as ?api_key=..." },
  custom: { name: "Headers of your own", icon: "http", family: "call", blurb: "An API that takes several keys, in headers or the query" },
  digest: { name: "User and password (digest)", icon: "http", family: "call", blurb: "An API or device that takes HTTP digest sign-in" },
  oauth2: { name: "OAuth 2.0", icon: "http", family: "call", blurb: "Any OAuth 2.0 service: its token, kept fresh" },
  oauth1: { name: "OAuth 1.0a", icon: "http", family: "call", blurb: "An API that signs each request with OAuth 1.0a" },
  postgres: { name: "Postgres", icon: "postgres", family: "data", blurb: "A database for postgres steps" },
  mysql: { name: "MySQL or MariaDB", icon: "mysql", family: "data", blurb: "A database for mysql steps and triggers" }, // sql databases
  sqlserver: { name: "SQL Server", icon: "sqlserver", family: "data", blurb: "A database for sqlserver steps and triggers" }, // sql databases
  smtp: { name: "Mail server", icon: "email", family: "message", blurb: "Sends the e-mail steps' mail" },
  telegram: { name: "Telegram bot", icon: "telegram", family: "message", blurb: "A bot's token" },
  slack: { name: "Slack app", icon: "slack", family: "message", blurb: "A Slack app's bot token" },
  slack_webhook: { name: "Slack webhook", icon: "slack", family: "message", blurb: "A channel's incoming webhook" },
  discord_webhook: { name: "Discord webhook", icon: "discord", family: "message", blurb: "A channel's webhook" },
  teams_webhook: { name: "Teams webhook", icon: "teams", family: "message", blurb: "A channel's webhook" },
  google_chat_webhook: { name: "Google Chat webhook", icon: "google_chat", family: "message", blurb: "A space's webhook" },
  whatsapp: { name: "WhatsApp Business", icon: "whatsapp", family: "message", blurb: "The Cloud API's token and number" },
  // storage
  ssh: { name: "SSH server", icon: "storage", family: "call", blurb: "A server commands are run on" }, // command and SSH
  jwt: { name: "Token signing key", icon: "jwt", family: "data", blurb: "Signs and checks JSON Web Tokens: in a step, or those a webhook's callers send" }, // data steps; webhook sign-ins
  vnc: { name: "Desktop (VNC)", icon: "storage", family: "ai", blurb: "A desktop's VNC password, for computer steps" }, // computer use
  sftp: { name: "SFTP server", icon: "storage", family: "data", blurb: "Files on a server reached over SSH" },
  ftp: { name: "FTP server", icon: "storage", family: "data", blurb: "Files on an FTP server, over TLS unless you say" },
  s3: { name: "S3 storage", icon: "storage", family: "data", blurb: "AWS S3, MinIO, Cloudflare R2, Wasabi, Backblaze B2" },
  redis: { name: "Redis", icon: "redis", family: "data", blurb: "Keys, values, lists and channels" },
  // storage places
  azure_blob: { name: "Azure Blob Storage", icon: "storage", family: "data", blurb: "A storage account's container, by its key or a SAS token" },
  gcs: { name: "Google Cloud Storage", icon: "storage", family: "data", blurb: "A bucket, by a service account's key file" },
  box_token: { name: "Box (developer token)", icon: "storage", family: "data", blurb: "For trying a workflow: it lasts an hour" },
  // vector stores
  qdrant: { name: "Qdrant", icon: "vector_store", family: "data", blurb: "A vector database for vector stores" },
  weaviate: { name: "Weaviate", icon: "vector_store", family: "data", blurb: "A vector database for vector stores" },
  milvus: { name: "Milvus or Zilliz", icon: "vector_store", family: "data", blurb: "A vector database for vector stores" },
  chroma: { name: "Chroma", icon: "vector_store", family: "data", blurb: "A vector database for vector stores" },
  pinecone: { name: "Pinecone", icon: "vector_store", family: "data", blurb: "A vector database for vector stores" },
  mongodb: { name: "MongoDB", icon: "mongodb", family: "data", blurb: "Documents for mongodb steps, Atlas Vector Search, agents' memory" },
  ldap: { name: "LDAP directory", icon: "ldap", family: "data", blurb: "OpenLDAP, Active Directory or another directory, for ldap steps" },
  imap: { name: "Mailbox (IMAP)", icon: "mailbox", family: "message", blurb: "Any mailbox: Gmail, Outlook, your host's" }, // messaging
  nats: { name: "NATS (Device Connect)", icon: "topic", family: "call", blurb: "Devices on Device Connect, for an agent's device tools" }, // devices
  // outside stores of secrets: another credential's field reads secret://<this one's name>/<path>#<key>
  aws_secrets_manager: { name: "AWS Secrets Manager", icon: "storage", family: "data", blurb: "A store of secrets other credentials read from" },
  hashicorp_vault: { name: "HashiCorp Vault", icon: "storage", family: "data", blurb: "A store of secrets (KV version 2)" },
  azure_key_vault: { name: "Azure Key Vault", icon: "storage", family: "data", blurb: "A store of secrets, read as an app" },
  google_secret_manager: { name: "Google Secret Manager", icon: "storage", family: "data", blurb: "A store of secrets, read as a service account" },
  onepassword_connect: { name: "1Password Connect", icon: "storage", family: "data", blurb: "Items of 1Password vaults, through a Connect server" },
  infisical: { name: "Infisical", icon: "storage", family: "data", blurb: "A store of secrets, read as a machine identity" },
};

/** outside stores of secrets: what a secret field may hold instead of its value. */
export const STORE_HINT = "or secret://<store>/<path>#<key> to read it from a store of secrets when it is used";

// outside stores of secrets: the fields of the stores' own credentials.
const STORE_FIELDS: Record<string, FieldLook> = {
  access_key_id: { label: "Access key id" },
  secret_access_key: { label: "Secret access key" },
  address: { label: "Address", placeholder: "https://vault.example.com:8200", wide: true },
  role_id: { label: "AppRole role id", hint: "instead of a token" },
  secret_id: { label: "AppRole secret id" },
  mount: { label: "KV mount", placeholder: "secret" },
  namespace: { label: "Namespace", hint: "Vault Enterprise or HCP" },
  vault: { label: "Key vault's name", placeholder: "shop-vault" },
  tenant_id: { label: "Tenant id" },
  service_account_key: { label: "Service account key file", placeholder: '{"type": "service_account", ...}', multiline: true, wide: true, hint: "the JSON Google gives" },
  project: { label: "Project", hint: "if not the service account's own" },
  project_id: { label: "Project id" },
  environment: { label: "Environment", placeholder: "prod" },
};

// devices: a NATS server's fields (username, password and ca are shared).
const NATS_FIELDS: Record<string, FieldLook> = {
  url: { label: "Server", placeholder: "nats://registry.lab:4222 (tls:// for TLS)", wide: true },
  tenant: { label: "Tenant", placeholder: "default" },
  creds: { label: "Credentials file", placeholder: "The whole .creds file", multiline: true, wide: true, hint: "a user's JWT and NKey seed, as Device Connect's secure setup makes" },
  nkey_seed: { label: "NKey seed", placeholder: "SU...", hint: "instead of a .creds file, where the server takes an NKey alone" },
  token: { label: "Token", hint: "where the server takes a token" },
};

// vector stores: the fields of the vector databases' credentials.
const VECTOR_FIELDS: Record<string, Record<string, FieldLook>> = {
  qdrant: { url: { label: "Address", placeholder: "https://<cluster>.cloud.qdrant.io:6333", wide: true }, api_key: { label: "API key", hint: "if the server asks for one" } },
  weaviate: { url: { label: "Address", placeholder: "https://<cluster>.weaviate.cloud", wide: true }, api_key: { label: "API key", hint: "if the server asks for one" } },
  milvus: {
    url: { label: "Address", placeholder: "https://<host>:19530, or Zilliz Cloud's endpoint", wide: true },
    token: { label: "Token", hint: "user:password, or an API key" },
    database: { label: "Database", placeholder: "default" },
  },
  chroma: {
    url: { label: "Address", placeholder: "https://<host>:8000", wide: true },
    api_key: { label: "API key", hint: "Chroma Cloud's, or your server's token" },
    tenant: { label: "Tenant", placeholder: "default_tenant" },
    database: { label: "Database", placeholder: "default_database" },
  },
  pinecone: {
    api_key: { label: "API key" },
    cloud: { label: "Cloud", options: ["aws", "gcp", "azure"], hint: "where new indexes are made" },
    region: { label: "Region", placeholder: "us-east-1" },
    url: { label: "Control address", placeholder: "https://api.pinecone.io", hint: "only to reach another", wide: true },
  },
  ldap: {
    url: { label: "Server", placeholder: "ldaps://ldap.example.com, or ldap://host:389 (StartTLS)", wide: true },
    bind_dn: { label: "Who signs in (bind DN)", placeholder: "cn=openduct,ou=services,dc=example,dc=com", wide: true },
    security: { label: "Security", options: ["starttls", "tls", "none"], hint: "ldaps:// is TLS; none only on a network you trust" },
  },
  mongodb: {
    url: { label: "Cluster", placeholder: "mongodb+srv://cluster0.abcde.mongodb.net", wide: true },
    auth_source: { label: "Users kept in", placeholder: "admin" },
    tls: { label: "TLS", options: ["true", "false"], hint: "on for mongodb+srv" },
  },
};

/** How a kind of credential looks: OpenDuct's own as above; an app's sign-in by its app's name and icon. */
export function kindLook(kind: string, label?: string, app?: string | null, service?: string | null): KindLook {
  return KIND_LOOK[kind] ?? { name: service || kind, icon: app ?? "http", family: "call", blurb: label ?? "" };
}

export type FieldLook = { label: string; hint?: string; placeholder?: string; options?: string[]; multiline?: boolean; wide?: boolean };

const FIELDS: Record<string, FieldLook> = {
  base_url: { label: "Address", placeholder: "https://models.example.com/v1", wide: true },
  api_key: { label: "Key" },
  model: { label: "Model", hint: "when a step names none" },
  embedding_model: { label: "Embedding model", hint: "for Embed text" },
  api: { label: "API shape", options: ["chat_completions", "messages"], hint: "chat_completions is the standard" },
  key_header: { label: "Key header", placeholder: "Authorization", hint: "if the service wants another" },
  no_thinking: { label: "Turn thinking off with", placeholder: "reasoning_effort, reasoning, enable_thinking, thinking, think or none", hint: "chat_completions: the way this service takes" },
  headers: { label: "Extra headers", placeholder: '{"name": "value"}', multiline: true, wide: true, hint: "JSON" },
  token: { label: "Token" },
  name: { label: "Header name", placeholder: "X-Api-Key" },
  value: { label: "Header value" },
  username: { label: "User" },
  password: { label: "Password" },
  tls: { label: "TLS", options: ["require", "disable"] },
  ca: { label: "CA certificate", placeholder: "-----BEGIN CERTIFICATE-----", multiline: true, wide: true, hint: "PEM, if not a public one" },
  host: { label: "Server", placeholder: "smtp.example.com" },
  from: { label: "From", placeholder: "Shop <shop@example.com>" },
  port: { label: "Port", placeholder: "587" },
  security: { label: "Security", options: ["starttls", "tls", "none"] },
  bot_token: { label: "Bot token" },
  access_token: { label: "Access token" },
  phone_number_id: { label: "Phone number id" },
  api_version: { label: "API version", placeholder: "v21.0" },
  // storage
  private_key: { label: "Private key", placeholder: "The whole key file, as ssh-keygen makes it", multiline: true, wide: true, hint: "instead of a password; not protected by a passphrase" },
  host_key: { label: "Server's key", placeholder: "ssh-ed25519 AAAA... or SHA256:...", wide: true, hint: "kept the first time when empty, then required" },
  folder: { label: "Folder", placeholder: "/upload", hint: "paths are inside it" },
  access_key: { label: "Access key" },
  secret_key: { label: "Secret key" },
  session_token: { label: "Session token", hint: "for temporary keys" },
  region: { label: "Region", placeholder: "us-east-1" },
  endpoint: { label: "Address", placeholder: "https://<account>.r2.cloudflarestorage.com", wide: true, hint: "for a store other than AWS" },
  path_style: { label: "Bucket in the path", options: ["true", "false"], hint: "true by default with an address" },
  bucket: { label: "Bucket", placeholder: "orders" },
  prefix: { label: "Prefix", placeholder: "exports/", hint: "every key is inside it" },
  // storage places
  account: { label: "Storage account", placeholder: "mystorage" },
  shared_key: { label: "Account key", hint: "or a SAS token" },
  sas_token: { label: "SAS token", placeholder: "sv=...&sig=...", wide: true, hint: "instead of the key; no addresses of its own" },
  container: { label: "Container", placeholder: "orders" },
  key_file: { label: "Service account key file", placeholder: '{"type": "service_account", ...}', multiline: true, wide: true, hint: "the JSON Google gives" },
  // messaging: an imap credential's own fields (host, port, security, username and password are shared)
  refresh_token: { label: "Refresh token", hint: "with the token address and client id, the access token is kept fresh" },
  token_url: { label: "Token address", placeholder: "https://oauth2.googleapis.com/token", wide: true },
  client_id: { label: "Client ID", hint: "of your app at the service" },
  client_secret: { label: "Client secret" },
};

// data steps: the fields of a jwt credential.
const JWT_FIELDS: Record<string, FieldLook> = {
  secret: { label: "Shared secret", hint: "for HS256, HS384 and HS512" },
  // The placeholder in two pieces: no line of the source has a key's shape, for secret scanners to stop on.
  private_key: { label: "Private key", placeholder: "-----BEGIN PRIVATE" + " KEY-----", multiline: true, wide: true, hint: "PEM, to sign with RS, PS, ES or EdDSA" },
  public_key: { label: "Public key", placeholder: "-----BEGIN PUBLIC KEY-----", multiline: true, wide: true, hint: "PEM, to check; the private key's own when empty" },
  // webhook sign-ins: what a webhook's callers' tokens must say
  issuer: { label: "Issuer", placeholder: "https://id.example.com", hint: "iss a webhook's callers' tokens must have" },
  audience: { label: "Audience", hint: "aud a webhook's callers' tokens must hold" },
};

// sql databases: the fields of a MySQL or SQL Server credential.
const DATABASE_FIELDS: Record<string, FieldLook> = {
  host: { label: "Server", placeholder: "db.example.com" },
  port: { label: "Port", placeholder: "3306 or 1433" },
  database: { label: "Database", placeholder: "shop" },
  tls: { label: "TLS", options: ["require", "strict", "disable"], hint: "strict: SQL Server 2022 and later" },
  certificate: { label: "Server certificate", placeholder: "-----BEGIN CERTIFICATE-----", multiline: true, wide: true, hint: "PEM: trusted as it is, for one of its own making" },
};

// the http step: the fields of its own kinds of credential beyond bearer, header and basic.
const HTTP_FIELDS: Record<string, Record<string, FieldLook>> = {
  query: { name: { label: "Name in the query", placeholder: "api_key" }, value: { label: "Key" } },
  custom: {
    headers: { label: "Headers", placeholder: '{"X-Api-Key": "...", "X-Api-Secret": "..."}', multiline: true, wide: true, hint: "JSON" },
    query: { label: "Query values", placeholder: '{"api_key": "..."}', multiline: true, wide: true, hint: "JSON" },
  },
  oauth2: {
    grant: { label: "How it gets a token", options: ["client_credentials", "authorization_code"], hint: "authorization_code: a person signs in" },
    token_url: { label: "Token address", placeholder: "https://auth.example.com/oauth/token", wide: true },
    authorize_url: { label: "Sign-in address", placeholder: "https://auth.example.com/authorize", wide: true, hint: "for authorization_code" },
    scope: { label: "Scopes", placeholder: "read write", hint: "separated by spaces" },
    audience: { label: "Audience", hint: "if the service asks for one" },
    client_auth: { label: "Client id and secret sent", options: ["body", "basic"], hint: "basic: as HTTP basic" },
  },
  oauth1: {
    consumer_key: { label: "Consumer key" },
    consumer_secret: { label: "Consumer secret" },
    token: { label: "Token" },
    token_secret: { label: "Token secret" },
    signature: { label: "Signed by", options: ["HMAC-SHA1", "HMAC-SHA256", "PLAINTEXT"] },
    realm: { label: "Realm", hint: "if the service asks for one" },
  },
};

/** Fields OpenDuct keeps itself (a token it fetched): not asked for. */
export const KEPT_FIELDS: Record<string, string[]> = { oauth2: ["access_token", "refresh_token", "expires_at"] };

/** How field `name` of a `kind` credential is shown. */
export function fieldLook(kind: string, name: string): FieldLook {
  if (HTTP_FIELDS[kind]?.[name]) return HTTP_FIELDS[kind]![name]!;
  if (KIND_LOOK[kind]?.blurb.includes("secrets") || kind === "onepassword_connect") {
    if (kind === "infisical" && name === "address") return { label: "Address", placeholder: "https://app.infisical.com", hint: "a server of your own", wide: true };
    if (kind === "aws_secrets_manager" && name === "endpoint") return { label: "Address", placeholder: "https://vpce-....secretsmanager.us-east-1.vpce.amazonaws.com", hint: "a VPC endpoint's", wide: true };
    if (STORE_FIELDS[name]) return STORE_FIELDS[name]!;
  }
  if ((kind === "mysql" || kind === "sqlserver") && DATABASE_FIELDS[name]) return DATABASE_FIELDS[name]!; // sql databases
  if (kind === "jwt" && JWT_FIELDS[name]) return JWT_FIELDS[name]!; // data steps
  // storage places: an Azure account's own address, for a store other than Azure's.
  if (kind === "azure_blob" && name === "endpoint") return { label: "Address", placeholder: "http://127.0.0.1:10000/devstoreaccount1", wide: true, hint: "Azurite, or a store other than Azure's" };
  if (kind === "azure_blob" && name === "prefix") return { label: "Prefix", placeholder: "exports/", hint: "every name is inside it" };
  if (VECTOR_FIELDS[kind]?.[name]) return VECTOR_FIELDS[kind]![name]!; // vector stores
  if (kind === "nats" && NATS_FIELDS[name]) return NATS_FIELDS[name]!; // devices
  if (name === "url") {
    if (kind === "redis") return { label: "Server", placeholder: "redis://host:6379/0 (rediss:// for TLS)", wide: true }; // storage
    return kind === "postgres"
      ? { label: "Database", placeholder: "postgres://host:5432/database", wide: true }
      : { label: "Webhook address", placeholder: "https://...", wide: true };
  }
  if (name === "base_url" && kind !== "ai") return { label: "API address", hint: "only for a server of your own", wide: true };
  return FIELDS[name] ?? { label: name };
}
