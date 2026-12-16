// The standard library's API, from `uni doc --std --format json`: every module, item and signature.
import type { APIRoute } from 'astro';
import api from '../generated/std-api.json';

export const GET: APIRoute = () =>
	new Response(JSON.stringify(api), { headers: { 'Content-Type': 'application/json; charset=utf-8' } });
