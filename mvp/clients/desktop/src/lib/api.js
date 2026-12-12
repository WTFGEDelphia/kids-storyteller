/* 武松打虎 · 桌面客户端 API 层（与 mvp/clients/web/app.js 同一份服务端契约）
 *
 * - 服务器地址可配置，存在 localStorage 的 wusong_server_url 键，
 *   默认 http://localhost:8080。Web 客户端用同源 ""，桌面壳跑在
 *   tauri://localhost 上、没有同源后端，所以默认必须是绝对地址。
 * - 设备令牌存在 localStorage 的 wusong_device_token 键（与 Web 客户端
 *   同键，同一台机器上两个客户端可共用令牌与续讲会话）。
 * - 令牌绝不放进 URL 查询串：音频用 fetch + Bearer 取 blob 再转 object URL。
 * - 服务端开着 permissive CORS，所以桌面壳直接用 fetch 即可，不需要
 *   Tauri HTTP 插件；若服务端收紧 CORS，再改走插件。
 */

export const TOKEN_KEY = 'wusong_device_token';
export const SESSION_KEY = 'wusong_session_id';
export const SERVER_URL_KEY = 'wusong_server_url';

export const DEFAULT_SERVER_URL = 'http://localhost:8080';

export const BEAT_TITLES = {
	B01: '出发',
	B02: '酒店喝酒',
	B03: '店家提醒',
	B04: '上山',
	B05: '老虎来了',
	B06: '打趴老虎',
	B07: '天亮下山',
	B08: '结尾点题'
};

export const TOTAL_BEATS = 8;

export const SAFETY_LINE = '遇到危险要大声喊大人，不一个人进山。小朋友不能喝酒。';

export function beatNumber(beatId) {
	const n = parseInt((beatId || '').replace('B', ''), 10);
	return Number.isFinite(n) ? n : 1;
}

function storageGet(key) {
	try {
		return localStorage.getItem(key) || '';
	} catch {
		return '';
	}
}

function storageSet(key, value) {
	try {
		if (value) localStorage.setItem(key, value);
		else localStorage.removeItem(key);
	} catch {
		/* 无痕模式等 localStorage 不可用时忽略 */
	}
}

export function getServerUrl() {
	const saved = storageGet(SERVER_URL_KEY).trim().replace(/\/+$/, '');
	return saved || DEFAULT_SERVER_URL;
}

export function setServerUrl(url) {
	storageSet(SERVER_URL_KEY, url.trim().replace(/\/+$/, ''));
}

export function getToken() {
	return storageGet(TOKEN_KEY);
}

export function setToken(token) {
	storageSet(TOKEN_KEY, token);
}

export function getStoredSessionId() {
	return storageGet(SESSION_KEY);
}

export function storeSessionId(id) {
	storageSet(SESSION_KEY, id);
}

function authHeaders(extra) {
	const headers = { ...(extra || {}) };
	const token = getToken();
	if (token) headers['Authorization'] = 'Bearer ' + token;
	return headers;
}

function apiUrl(path) {
	return getServerUrl() + path;
}

class ApiError extends Error {
	constructor(status, message) {
		super(message || 'HTTP ' + status);
		this.status = status;
	}
}

/** 带 Bearer 的 JSON 调用；401 抛 status=401 的错，供界面提示重贴令牌。 */
export async function apiFetch(path, options) {
	const opts = { ...(options || {}) };
	opts.headers = authHeaders(opts.headers);
	let res;
	try {
		res = await fetch(apiUrl(path), opts);
	} catch (e) {
		// 服务端没起来 / 地址配错了：统一成 status 0，界面显示“服务器未启动”。
		throw new ApiError(0, 'cannot reach server: ' + (e && e.message ? e.message : e));
	}
	if (res.status === 401) throw new ApiError(401, 'HTTP 401');
	if (!res.ok) throw new ApiError(res.status, 'HTTP ' + res.status);
	return res.json();
}

/** 带 Bearer 取音频 blob，返回 object URL；调用方换节时用 revokeAudioUrl 释放。 */
let currentAudioObjectUrl = '';

export async function fetchAudioObjectUrl(audioUrl) {
	let res;
	try {
		res = await fetch(apiUrl(audioUrl), { headers: authHeaders() });
	} catch (e) {
		throw new ApiError(0, 'cannot reach server: ' + (e && e.message ? e.message : e));
	}
	if (res.status === 401) throw new ApiError(401, 'HTTP 401');
	if (!res.ok) throw new ApiError(res.status, 'HTTP ' + res.status);
	const blob = await res.blob();
	revokeAudioUrl();
	currentAudioObjectUrl = URL.createObjectURL(blob);
	return currentAudioObjectUrl;
}

export function revokeAudioUrl() {
	if (currentAudioObjectUrl) {
		URL.revokeObjectURL(currentAudioObjectUrl);
		currentAudioObjectUrl = '';
	}
}

export async function checkHealth() {
	const data = await apiFetch('/api/health');
	if (data && data.status === 'ok') return data;
	throw new Error('health not ok');
}

export async function createSession(ageBand, mode, voice) {
	return apiFetch('/api/sessions', {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({ age_band: ageBand, mode: mode || 'guided', voice: voice || 'xiao-ya' })
	});
}

/** 音色选择列表：{default, voices: [{id, label}]}，Piper 小雅在最前。 */
export async function listVoices() {
	return apiFetch('/api/voices');
}

export async function getSession(sessionId) {
	return apiFetch('/api/sessions/' + encodeURIComponent(sessionId));
}

export async function postTurn(sessionId, choiceId, choiceText, childText) {
	const body = { choice_id: choiceId, choice_text: choiceText };
	// 自由说话：child_text 让服务端在本节内回一句，不推进故事；
	// 不传时就是普通的选项轮次。
	if (childText) body.child_text = childText;
	return apiFetch('/api/sessions/' + encodeURIComponent(sessionId) + '/turns', {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify(body)
	});
}

/** 录音转文字 + 拼音容错匹配：命中选项返回 matched_choice_id。 */
export async function postStt(sessionId, beatId, audioBase64, format) {
	return apiFetch('/api/stt', {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({
			session_id: sessionId,
			beat_id: beatId,
			audio_base64: audioBase64,
			format: format
		})
	});
}

/** 录音 Blob 转 base64（去掉 data: 前缀），供 postStt 用。 */
export function blobToBase64(blob) {
	return new Promise((resolve, reject) => {
		const reader = new FileReader();
		reader.onload = () => {
			const dataUrl = String(reader.result || '');
			resolve(dataUrl.slice(dataUrl.indexOf(',') + 1));
		};
		reader.onerror = () => reject(new Error('read blob failed'));
		reader.readAsDataURL(blob);
	});
}

/** 按句切分讲述文本（服务端每轮 2–3 句），与 Web 客户端同一规则。 */
export function splitSentences(text) {
	return String(text || '')
		.split(/(?<=[。！？；])/)
		.map((s) => s.trim())
		.filter(Boolean);
}
