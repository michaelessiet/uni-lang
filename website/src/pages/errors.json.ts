// Every compiler error code with its explanation, from `uni explain`.
import type { APIRoute } from 'astro';
import errors from '../generated/errors.json';

export const GET: APIRoute = () =>
	new Response(JSON.stringify(errors), { headers: { 'Content-Type': 'application/json; charset=utf-8' } });
