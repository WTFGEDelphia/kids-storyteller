<script>
	// 武松打虎 · 儿童 AI 讲故事桌面客户端（Tauri + SvelteKit，slice B）
	// 与 mvp/clients/web 的三个画面、同一套服务端 API 契约一一对应：
	// 开始（年龄选择）/ 讲故事 / 结尾；令牌、续讲、音频、语音辅助的行为
	// 都与 Web 客户端一致。桌面壳多一个“服务器地址”设置（见 api.js）。
	import { onMount } from 'svelte';
	import {
		BEAT_TITLES,
		DEFAULT_SERVER_URL,
		TOTAL_BEATS,
		beatNumber,
		blobToBase64,
		checkHealth,
		createSession,
		fetchAudioObjectUrl,
		getServerUrl,
		getSession,
		getStoredSessionId,
		getToken,
		listVoices,
		postStt,
		postTurn,
		revokeAudioUrl,
		setServerUrl,
		setToken,
		splitSentences,
		storeSessionId
	} from '$lib/api.js';

	// ============ 状态 ============
	let screen = $state('start'); // 'start' | 'story' | 'end'
	let ageBand = $state('3-4');
	let storyMode = $state('guided'); // 'guided' 跟着故事走 | 'free' 自由聊故事
	let storyVoice = $state('xiao-ya'); // 讲述音色 id，来自 GET /api/voices
	let voices = $state([]); // [{id, label}]，<=1 种时不显示音色选择
	let sessionId = $state(null);
	let currentBeatId = $state(null);
	let currentChoices = $state([]); // [{id, label}]
	let storySentences = $state([]);
	let endSentences = $state([]);
	let isFallback = $state(false);
	let serverReachable = $state(false);
	let serverVersion = $state('');
	let healthLine = $state('正在检查服务器……');
	let healthOk = $state(false);
	let showServerError = $state(false);
	let startDisabled = $state(false);
	let turnLoading = $state(false);
	let resumeHint = $state('');
	let resumeDisabled = $state(false);

	// 音频
	let audioEl = $state(null);
	let audioState = $state('点“播放”听小雅姐姐讲');
	let playDisabled = $state(true);
	let playLabel = $state('🔊 播放');

	// 自动播放（本 slice）：播完录音后等 3 秒，没人选、没人说话，
	// 就自动提交默认选项（本年龄档的第 1 个）当作普通轮次。
	// B08 是结尾，不自动推进。点选、按住说话、关掉自动播都会取消倒计时。
	const AUTOPLAY_DELAY_MS = 3000;
	const AUTOPLAY_NO_AUDIO_DELAY_MS = 10000; // 没录音/播不出来时也别卡住
	let autoplayOn = $state(true);
	let autoplayTimer = null;
	let autoplayCountdown = null;
	let autoplayRemaining = $state(0);
	let autoplayHint = $state('');
	let audioEnded = false;

	// 随时说话（本 slice 常驻）：按住大按钮说话，松开就发，故事里任何
	// 时候都能说。命中选项就推进，没命中当聊天回一句，不推进故事；
	// 没听清就不调模型，只提示再说一遍。需要 MediaRecorder +
	// getUserMedia（Tauri webview 里与浏览器同一套 API）。
	let callStatus = $state('按住下面那个按钮说话，松开我就听见啦。');
	let talkDisabled = $state(false);
	let talkRecording = $state(false);
	let callRecorder = null;
	let callChunks = [];
	let callStream = null;
	let callRecording = false;
	let callStopTimer = null;
	let callDiscard = false;
	let callPausedAudio = false;

	// 家长设置：设备令牌
	let tokenInput = $state('');
	let tokenStatus = $state('');
	let hasToken = $state(false);
	let hasStoredSession = $state(false);

	function refreshStoredSession() {
		hasStoredSession = !!getStoredSessionId();
	}

	// 家长设置：服务器地址（桌面壳新增）
	let serverInput = $state('');
	let serverStatus = $state('');

	function refreshTokenUi() {
		hasToken = !!getToken();
		refreshStoredSession();
		tokenStatus = hasToken
			? '✅ 已保存设备令牌（存在本机，不会上传到别处）'
			: '未保存令牌：请家长粘贴服务器签发的设备令牌。';
	}

	function refreshServerUi() {
		serverInput = getServerUrl();
		serverStatus = '当前服务器地址：' + getServerUrl();
	}

	function tokenInvalid() {
		tokenStatus = '令牌无效或已过期/吊销，请家长重新粘贴有效的设备令牌。';
		refreshTokenUi();
	}

	// ============ 健康检查 ============
	async function doCheckHealth() {
		try {
			const data = await checkHealth();
			serverReachable = true;
			serverVersion = data.version || '';
			healthLine = '✅ 服务器已连接（故事 ' + serverVersion + '）';
			healthOk = true;
			showServerError = false;
			return true;
		} catch {
			serverReachable = false;
			healthLine = '⚠️ 服务器未连接';
			healthOk = false;
			return false;
		}
	}

	// ============ 会话与轮次 ============
	async function startStory() {
		if (!getToken()) {
			refreshTokenUi();
			document.getElementById('token-input')?.focus();
			return;
		}
		startDisabled = true;
		showServerError = false;
		try {
			const data = await createSession(ageBand, storyMode, storyVoice);
			sessionId = data.session_id;
			storeSessionId(sessionId);
			refreshStoredSession();
			currentBeatId = data.current_beat_id || 'B01';
			serverReachable = true;
			screen = 'story';
			// 创建会话只返回 current_beat_id，不含讲述文本：再发一轮
			// choice_id="start" 取第一节拍的讲述（服务端将来直接返回
			// text 时直接用它，已做兼容，与 Web 客户端一致）。
			if (data.text) {
				renderTurn({
					session_id: sessionId,
					beat_id: currentBeatId,
					next_beat_id: data.next_beat_id || null,
					text: data.text,
					audio_url: data.audio_url || null,
					choices: data.choices || [],
					is_end: false,
					fallback: data.fallback || false
				});
			} else {
				await doPostTurn('start', '');
			}
		} catch (e) {
			if (e && e.status === 401) {
				tokenInvalid();
			} else {
				showServerError = true;
			}
			startDisabled = false;
		}
	}

	async function resumeStory() {
		const savedId = getStoredSessionId();
		if (!savedId || !getToken()) return;
		resumeDisabled = true;
		resumeHint = '正在找回上次的故事……';
		try {
			const info = await getSession(savedId);
			if (info.finished) {
				storeSessionId('');
				refreshStoredSession();
				resumeHint = '上次的故事已经讲完了，开始一个新故事吧。';
				refreshTokenUi();
				return;
			}
			sessionId = info.session_id;
			ageBand = info.age_band || ageBand;
			storyMode = info.mode === 'free' ? 'free' : 'guided';
			if (info.voice) storyVoice = info.voice;
			currentBeatId = info.current_beat_id || 'B01';
			resumeHint =
				'上次讲到第 ' + beatNumber(currentBeatId) + ' / ' + TOTAL_BEATS + ' 节，继续讲。';
			screen = 'story';
			await doPostTurn('continue', '');
		} catch (e) {
			if (e && e.status === 401) {
				tokenInvalid();
			} else {
				storeSessionId('');
				refreshStoredSession();
				resumeHint = '找不回上次的故事了，请开始一个新故事。';
				refreshTokenUi();
			}
		} finally {
			resumeDisabled = false;
		}
	}

	async function doPostTurn(choiceId, choiceText, childText) {
		if (!sessionId) return;
		// 提交锁：倒计时自动提交与点选/语音几乎同时到达时，只发第一轮，
		// 第二轮直接丢弃，不会把故事多推一节。turnLoading 兼作这把锁。
		if (turnLoading) return;
		clearAutoplayTimer(); // 新一轮开始：上一轮的自动推进倒计时作废
		// 选项留在界面上但置灰（disabled={turnLoading}）：等模型回话的
		// 几秒里，孩子点按能看到按钮是“等一下”的状态，而不是按钮突然
		// 消失、以为按键坏了；置灰的按钮点按无效，也不会重复提交。
		turnLoading = true;
		try {
			const data = await postTurn(sessionId, choiceId, choiceText, childText);
			renderTurn(data);
		} catch (e) {
			turnLoading = false;
			if (e && e.status === 401) {
				tokenInvalid();
				screen = 'start';
			} else {
				showServerError = true;
				screen = 'start';
			}
		} finally {
			startDisabled = false;
		}
	}

	function renderTurn(data) {
		// 先停掉上一节的录音，再换文字/音频（见 stopCurrentAudio）。
		stopCurrentAudio();
		turnLoading = false;
		currentBeatId = data.beat_id || currentBeatId;
		currentChoices = Array.isArray(data.choices) ? data.choices : [];
		isFallback = !!data.fallback;

		if (data.is_end) {
			clearAutoplayTimer();
			renderEnd(data);
			return;
		}

		// 这轮的回话放完了（setupAudio 会自动播放），轮到孩子说/选：
		// 想说话就按住麦克风，不想说就等 3 秒，故事自己继续讲。
		callStatus = data.free_speech
			? '小雅姐姐说完啦，到你说，按住说话；不想说就等一会儿，故事自己会继续讲。'
			: '讲到下一节啦，到你说，按住说话；不想说就等一会儿，故事自己会继续讲。';
		talkDisabled = false;

		storySentences = splitSentences(data.text);
		setupAudio(data.audio_url);
	}

	function renderEnd(data) {
		endSentences = splitSentences(data.text);
		screen = 'end';
		storeSessionId(''); // 故事讲完，存的续讲会话失效
		refreshStoredSession();
		refreshTokenUi();
		if (data.audio_url) {
			fetchAudioObjectUrl(data.audio_url)
				.then((url) => {
					// 结尾复用同一个 audio 播放器，不再 new 一个：
					// 两个播放器会互相盖着放，结尾文字和上一节的录音会重叠。
					if (!audioEl) return;
					audioEl.src = url;
					audioEl.load();
					audioEl.play().catch(() => {
						/* 浏览器拦截自动播放时忽略，结尾无播放按钮 */
					});
				})
				.catch(() => {
					/* 录音加载失败时只看文字 */
				});
		}
	}

	// ============ 音频（带 Bearer 取 blob 再播放，绝不把 token 放 URL） ============
	// 换节前先停掉正在放的录音：新节文字是立刻换的，新录音要下载完才能播，
	// 不停旧的，旧录音会盖在新文字上继续放。已暂停时 pause() 是空操作。
	function stopCurrentAudio() {
		if (audioEl) audioEl.pause();
	}

	async function setupAudio(audioUrl) {
		if (!audioEl) return;
		audioEnded = false;
		if (!audioUrl) {
			revokeAudioUrl();
			audioEl.removeAttribute('src');
			audioState = '本节没有录音，只看文字讲';
			playDisabled = true;
			// 没录音也别卡住：给足读文字的时间，再自动继续。
			scheduleAutoplay(AUTOPLAY_NO_AUDIO_DELAY_MS);
			return;
		}
		playDisabled = false;
		audioState = '正在准备录音……';
		try {
			audioEl.src = await fetchAudioObjectUrl(audioUrl);
			audioEl.load();
		} catch (e) {
			if (e && e.status === 401) {
				audioState = '令牌无效，请家长重新输入令牌';
				tokenInvalid();
			} else {
				audioState = '录音加载失败，先看文字讲吧';
				scheduleAutoplay(AUTOPLAY_NO_AUDIO_DELAY_MS);
			}
			return;
		}
		const attempt = audioEl.play();
		if (attempt && attempt.catch) {
			attempt
				.then(() => {
					audioState = '🔊 正在播放小雅姐姐的声音';
				})
				.catch(() => {
					audioState = '点“播放”听小雅姐姐讲';
					scheduleAutoplay(AUTOPLAY_NO_AUDIO_DELAY_MS);
				});
		}
	}

	function togglePlay() {
		if (!audioEl || !audioEl.src) return;
		if (audioEl.paused) {
			audioEl
				.play()
				.then(() => {
					audioState = '🔊 正在播放小雅姐姐的声音';
					playLabel = '⏸ 暂停';
				})
				.catch(() => {
					audioState = '播不出来，先看文字讲吧';
				});
		} else {
			audioEl.pause();
			playLabel = '🔊 播放';
			audioState = '已暂停，点“播放”继续听';
		}
	}

	function onAudioEnded() {
		playLabel = '🔊 再听一遍';
		audioState = '播完了，可以再听一遍';
		audioEnded = true;
		// 录音播完：给 3 秒选/说话，没人动就自动继续讲下一节。
		scheduleAutoplay(AUTOPLAY_DELAY_MS);
	}

	function onAudioPaused() {
		if (playLabel !== '🔊 再听一遍') playLabel = '🔊 播放';
	}

	// ============ 自动播放 ============
	function clearAutoplayTimer() {
		if (autoplayTimer) {
			clearTimeout(autoplayTimer);
			autoplayTimer = null;
		}
		if (autoplayCountdown) {
			clearInterval(autoplayCountdown);
			autoplayCountdown = null;
		}
		autoplayHint = '';
	}

	function updateAutoplayHint() {
		if (!autoplayTimer || !currentChoices.length) {
			autoplayHint = '';
			return;
		}
		autoplayHint =
			autoplayRemaining +
			' 秒后继续讲：' +
			currentChoices[0].label +
			'（不想等就点下面的按钮，或按住说话）';
	}

	function scheduleAutoplay(delayMs) {
		clearAutoplayTimer();
		if (!autoplayOn || !currentChoices.length || currentBeatId === 'B08') return;
		autoplayRemaining = Math.max(1, Math.round(delayMs / 1000));
		autoplayCountdown = setInterval(() => {
			autoplayRemaining -= 1;
			if (autoplayRemaining <= 0) {
				clearInterval(autoplayCountdown);
				autoplayCountdown = null;
			} else {
				updateAutoplayHint();
			}
		}, 1000);
		autoplayTimer = setTimeout(() => {
			clearAutoplayTimer();
			if (!currentChoices.length || !sessionId) return;
			const def = currentChoices[0];
			doPostTurn(def.id, def.label);
		}, delayMs);
		updateAutoplayHint(); // 注意：timer 赋值后再刷新提示，hint 函数会检查 timer
	}

	function setAutoplayOn(on) {
		autoplayOn = !!on;
		if (!autoplayOn) {
			clearAutoplayTimer();
		} else if (audioEnded && currentChoices.length) {
			// 录音已经播完了才打开：直接排 3 秒倒计时。
			scheduleAutoplay(AUTOPLAY_DELAY_MS);
		}
	}

	// ============ 随时说话（MediaRecorder + 服务端 STT，与 Web 客户端同一流程） ============
	function resumePausedAudio() {
		if (!callPausedAudio) return;
		callPausedAudio = false;
		if (audioEl && audioEl.src && audioEl.paused) {
			const attempt = audioEl.play();
			if (attempt && attempt.catch) attempt.catch(() => {});
		}
	}

	function audioFormatOf(blob) {
		const mime = blob.type || 'audio/webm';
		return mime.includes('mp4') || mime.includes('m4a')
			? 'm4a'
			: mime.includes('ogg')
				? 'ogg'
				: mime.includes('mp3')
					? 'mp3'
					: 'webm';
	}

	function stopCallRecording() {
		if (callStopTimer) {
			clearTimeout(callStopTimer);
			callStopTimer = null;
		}
		if (callRecorder && callRecorder.state !== 'inactive') {
			try {
				callRecorder.stop();
			} catch {
				/* already stopped */
			}
		}
	}

	async function sendCallVoice(blob) {
		if (!sessionId || !currentBeatId) {
			callStatus = '请先开始讲故事，再说话。';
			return;
		}
		talkDisabled = true;
		callStatus = '正在听写，请稍等……';
		try {
			const audioBase64 = await blobToBase64(blob);
			const data = await postStt(sessionId, currentBeatId, audioBase64, audioFormatOf(blob));
			const transcript = (data.transcript || '').trim();
			if (data.matched_choice_id && !data.fallback) {
				// 命中选项：当作选了它，讲下一节（和点按钮一样推进故事）。
				const choice = currentChoices.find((c) => c.id === data.matched_choice_id);
				callStatus = '你说的是：“' + transcript + '”，正在讲下一节……';
				await doPostTurn(data.matched_choice_id, choice ? choice.label : transcript);
				// 若本轮已被提交锁丢弃（上一轮还在等回话），把说话按钮恢复可用，
				// 否则麦克风按钮会一直灰着，看起来像坏了。
				talkDisabled = false;
			} else if (transcript) {
				// 没命中选项：自由说话——服务端在本节内回一句，不推进故事。
				callStatus = '你说的是：“' + transcript + '”，小雅姐姐想一想……';
				await doPostTurn(null, null, transcript);
				talkDisabled = false;
			} else {
				// 没听清：不调模型，不推进，只提示再说一遍；录音续上。
				callStatus = '没听清，再说一遍。';
				resumePausedAudio();
				talkDisabled = false;
			}
		} catch (e) {
			if (e && e.status === 401) {
				tokenInvalid();
				callStatus = '令牌无效，请家长重新输入令牌。';
			} else {
				callStatus = '语音服务暂时不可用，请点下面的按钮选一个吧。';
			}
			resumePausedAudio();
			talkDisabled = false;
		}
	}

	async function startCallRecording() {
		if (!navigator.mediaDevices || !window.MediaRecorder) {
			callStatus = '此设备不支持语音，请点下面的按钮选一个吧。';
			return;
		}
		if (callRecording) return;
		// 插话先停下正在放的录音，也取消本轮的自动推进倒计时。
		clearAutoplayTimer();
		if (audioEl && !audioEl.paused) {
			audioEl.pause();
			callPausedAudio = true;
		}
		let stream;
		try {
			stream = await navigator.mediaDevices.getUserMedia({ audio: true });
		} catch {
			callStatus = '打不开麦克风（可能没给权限），请点下面的按钮选一个吧。';
			return;
		}
		callStream = stream;
		callChunks = [];
		let recorder;
		try {
			const mimeType = MediaRecorder.isTypeSupported('audio/webm;codecs=opus')
				? 'audio/webm;codecs=opus'
				: '';
			recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);
		} catch {
			stream.getTracks().forEach((t) => t.stop());
			callStatus = '录音启动失败，请点下面的按钮选一个吧。';
			return;
		}
		callRecorder = recorder;
		recorder.ondataavailable = (event) => {
			if (event.data && event.data.size) callChunks.push(event.data);
		};
		recorder.onstop = () => {
			callRecording = false;
			callRecorder = null;
			talkRecording = false;
			stream.getTracks().forEach((t) => t.stop());
			if (callDiscard) {
				callDiscard = false;
				callChunks = [];
				return;
			}
			const blob = new Blob(callChunks, { type: recorder.mimeType || 'audio/webm' });
			callChunks = [];
			if (blob.size) sendCallVoice(blob);
			else {
				callStatus = '没录到声音，再按住说一遍。';
				resumePausedAudio();
				talkDisabled = false;
			}
		};
		recorder.onerror = () => {
			callRecording = false;
			callRecorder = null;
			talkRecording = false;
			stream.getTracks().forEach((t) => t.stop());
			callStatus = '语音没听清，再说一遍。';
			resumePausedAudio();
			talkDisabled = false;
		};
		try {
			recorder.start();
		} catch {
			stream.getTracks().forEach((t) => t.stop());
			callStatus = '录音启动失败，请点下面的按钮选一个吧。';
			return;
		}
		callRecording = true;
		talkRecording = true;
		callStatus = '正在听……松开就发过去。（最多 10 秒）';
		callStopTimer = setTimeout(stopCallRecording, 10000);
	}

	// ============ 家长设置 ============
	function saveToken() {
		const token = tokenInput.trim();
		if (!token) {
			tokenStatus = '请先粘贴令牌再点保存。';
			return;
		}
		if (!token.startsWith('wusong_')) {
			tokenStatus = '令牌格式不对，应以 wusong_ 开头，请检查后重新粘贴。';
			return;
		}
		setToken(token);
		tokenInput = '';
		refreshTokenUi();
		doCheckHealth();
		loadVoices();
	}

	function clearToken() {
		setToken('');
		storeSessionId('');
		refreshStoredSession();
		refreshTokenUi();
	}

	function saveServerUrl() {
		const url = serverInput.trim().replace(/\/+$/, '');
		if (!url) {
			serverStatus = '服务器地址不能为空。';
			return;
		}
		if (!/^https?:\/\//.test(url)) {
			serverStatus = '地址要以 http:// 或 https:// 开头，例如 http://localhost:8080。';
			return;
		}
		setServerUrl(url);
		refreshServerUi();
		serverStatus = '✅ 已保存服务器地址：' + getServerUrl() + '，正在重新检查……';
		doCheckHealth();
	}

	function resetServerUrl() {
		setServerUrl(DEFAULT_SERVER_URL);
		refreshServerUi();
		serverStatus = '已恢复默认地址：' + DEFAULT_SERVER_URL + '，正在重新检查……';
		doCheckHealth();
	}

	function again() {
		clearAutoplayTimer();
		if (callRecording) {
			callDiscard = true;
			stopCallRecording();
		}
		if (audioEl) audioEl.pause(); // 回到开始画面：结尾录音（同一个播放器）也停掉
		sessionId = null;
		storeSessionId('');
		refreshStoredSession();
		currentBeatId = null;
		currentChoices = [];
		revokeAudioUrl();
		screen = 'start';
		refreshTokenUi();
		doCheckHealth();
	}

	// 音色选择（2026-12-12）：服务器配了克隆音色时开始画面多一组按钮；
	// 只有 Piper 小雅、没令牌或拉取失败时不显示，行为与以前一致。
	async function loadVoices() {
		if (!getToken()) {
			voices = [];
			return;
		}
		try {
			const data = await listVoices();
			voices = (data && data.voices) || [];
			let saved = '';
			try {
				saved = localStorage.getItem('wusong_voice') || '';
			} catch {
				/* ignore */
			}
			if (voices.some((v) => v.id === saved)) storyVoice = saved;
			else if (!voices.some((v) => v.id === storyVoice)) storyVoice = data.default || 'xiao-ya';
		} catch {
			voices = [];
		}
	}

	function pickVoice(id) {
		storyVoice = id;
		try {
			localStorage.setItem('wusong_voice', id);
		} catch {
			/* ignore */
		}
	}

	onMount(() => {
		refreshStoredSession();
		refreshTokenUi();
		refreshServerUi();
		doCheckHealth();
		loadVoices();
	});
</script>

<div class="app">
	<header class="app-header">
		<h1>🐯 武松打虎</h1>
		<p class="subtitle">儿童 AI 讲故事 · 《水浒传》景阳冈</p>
	</header>

	<!-- 全局唯一的 audio 播放器：放在三个画面之外常驻，讲故事和结尾共用
	     同一个实例；画面切换不会销毁它，结尾不再 new Audio()。 -->
	<audio bind:this={audioEl} preload="auto" onended={onAudioEnded} onpause={onAudioPaused}></audio>

	{#if showServerError}
		<div class="error-box" role="alert">
			<p class="error-title">⚠️ 服务器未启动，请先启动 server</p>
			<p class="error-hint">在 <code>mvp/server/</code> 目录运行：<br /><code>cargo run</code></p>
			<p class="error-hint">服务起来后请刷新本页（API 地址：{getServerUrl()}）。</p>
			<button
				class="btn btn-secondary"
				type="button"
				onclick={async () => {
					if (await doCheckHealth()) showServerError = false;
				}}>再试一次</button
			>
		</div>
	{/if}

	{#if screen === 'start'}
		<main class="screen">
			<div class="cover">
				<div class="cover-emoji" aria-hidden="true">🐅</div>
				<p class="cover-text">武松要去阳谷县看哥哥武大郎，<br />路过景阳冈，遇见一只大老虎……</p>
			</div>

			<fieldset class="age-picker">
				<legend>你今年几岁？</legend>
				<div class="age-options">
					<button
						type="button"
						class="age-btn"
						class:selected={ageBand === '3-4'}
						aria-pressed={ageBand === '3-4'}
						onclick={() => (ageBand = '3-4')}
					>
						<span class="age-num">3–4 岁</span>
						<span class="age-desc">短句子 · 二选一</span>
					</button>
					<button
						type="button"
						class="age-btn"
						class:selected={ageBand === '5-6'}
						aria-pressed={ageBand === '5-6'}
						onclick={() => (ageBand = '5-6')}
					>
						<span class="age-num">5–6 岁</span>
						<span class="age-desc">长一点 · 三选一</span>
					</button>
				</div>
			</fieldset>

			<fieldset class="age-picker">
				<legend>想怎么听故事？</legend>
				<div class="age-options">
					<button
						type="button"
						class="age-btn"
						class:selected={storyMode === 'guided'}
						aria-pressed={storyMode === 'guided'}
						onclick={() => (storyMode = 'guided')}
					>
						<span class="age-num">跟着故事走</span>
						<span class="age-desc">按顺序讲 · 每节选一选</span>
					</button>
					<button
						type="button"
						class="age-btn"
						class:selected={storyMode === 'free'}
						aria-pressed={storyMode === 'free'}
						onclick={() => (storyMode = 'free')}
					>
						<span class="age-num">自由聊故事</span>
						<span class="age-desc">随便聊 · 想问就问</span>
					</button>
				</div>
			</fieldset>

			{#if voices.length > 1}
				<fieldset class="age-picker">
					<legend>想用谁的声音讲？</legend>
					<div class="age-options">
						{#each voices as v (v.id)}
							<button
								type="button"
								class="age-btn"
								class:selected={storyVoice === v.id}
								aria-pressed={storyVoice === v.id}
								onclick={() => pickVoice(v.id)}
							>
								<span class="age-num">🎙 {v.label}</span>
							</button>
						{/each}
					</div>
				</fieldset>
			{/if}

			<button
				class="btn btn-primary btn-big"
				type="button"
				disabled={startDisabled}
				onclick={startStory}>▶ 开始讲故事</button
			>
			<p class="health-line" class:ok={healthOk} class:bad={!healthOk && healthLine !== '正在检查服务器……'}>
				{healthLine}
			</p>

			{#if hasToken && hasStoredSession}
				<button
					class="btn btn-secondary"
					type="button"
					disabled={resumeDisabled}
					onclick={resumeStory}>↩ 继续上次的故事</button
				>
			{/if}
			{#if resumeHint}
				<p class="health-line">{resumeHint}</p>
			{/if}

			<details class="token-box">
				<summary>家长设置：设备令牌</summary>
				{#if !hasToken}
					<p class="token-prompt">
						请家长粘贴服务器签发的设备令牌（以 wusong_ 开头），才能开始讲故事。令牌只存在这台设备里，不会发给别人。
					</p>
				{/if}
				<label class="token-label" for="token-input">设备令牌</label>
				<input
					id="token-input"
					class="token-input"
					type="password"
					autocomplete="off"
					placeholder="wusong_……"
					inputmode="text"
					bind:value={tokenInput}
				/>
				<div class="token-actions">
					<button class="btn btn-secondary" type="button" onclick={saveToken}>保存令牌</button>
					<button class="btn btn-secondary" type="button" onclick={clearToken}>清除令牌</button>
				</div>
				<p class="health-line">{tokenStatus}</p>
			</details>

			<details class="server-box">
				<summary>家长设置：服务器地址</summary>
				<p class="server-prompt">
					讲故事的服务器地址。默认是本机 <code>http://localhost:8080</code>；服务器在别的电脑上时，改成那台电脑的地址（例如 <code>http://192.168.1.10:8080</code>）。
				</p>
				<label class="server-label" for="server-input">服务器地址</label>
				<input
					id="server-input"
					class="server-input"
					type="text"
					autocomplete="off"
					placeholder="http://localhost:8080"
					inputmode="url"
					bind:value={serverInput}
				/>
				<div class="server-actions">
					<button class="btn btn-secondary" type="button" onclick={saveServerUrl}>保存地址</button>
					<button class="btn btn-secondary" type="button" onclick={resetServerUrl}>恢复默认</button>
				</div>
				<p class="health-line">{serverStatus}</p>
			</details>
		</main>
	{/if}

	{#if screen === 'story'}
		<main class="screen">
			<div class="progress">
				<div class="progress-text">
					<span>第 {beatNumber(currentBeatId)} / {TOTAL_BEATS} 节</span> ·
					<span>{BEAT_TITLES[currentBeatId] || currentBeatId}</span> ·
					<span>{storyMode === 'free' ? '自由聊故事' : '跟着故事走'}</span>
				</div>
				<div class="progress-bar">
					<div class="progress-fill" style="width: {(beatNumber(currentBeatId) / TOTAL_BEATS) * 100}%"></div>
				</div>
			</div>

			{#if isFallback}
				<p class="offline-tag">（离线讲述）</p>
			{/if}

			<section class="story-text" aria-live="polite">
				{#each storySentences as sentence}
					<p>{sentence}</p>
				{/each}
				{#if storySentences.length === 0}
					<p>正在讲故事……</p>
				{/if}
			</section>

			<div class="audio-row">
				<button class="btn btn-audio" type="button" disabled={playDisabled} onclick={togglePlay}>
					{playLabel}
				</button>
				<span class="audio-state">{audioState}</span>
			</div>

			<div class="autoplay-row">
				<button
					class="btn btn-autoplay"
					type="button"
					onclick={() => setAutoplayOn(!autoplayOn)}
				>
					{autoplayOn ? '⏸ 自动继续：开' : '▶ 自动继续：关'}
				</button>
				{#if autoplayHint}
					<span class="autoplay-hint">{autoplayHint}</span>
				{/if}
			</div>

			<!-- 随时说话：按住说话，故事里任何时候都能说。语音命中选项就讲
			     下一节；没命中就当聊天回一句，不推进故事；没听清就再说一遍。
			     按钮一直都在，随时可以点；不想说话也不用点，播完等一会儿
			     故事自己会继续讲。 -->
			<div class="call-panel">
				<button
					class="btn btn-talk"
					class:talking={talkRecording}
					type="button"
					disabled={talkDisabled}
					onpointerdown={(event) => {
						event.preventDefault();
						if (!callRecording) startCallRecording();
					}}
					onpointerup={(event) => {
						event.preventDefault();
						stopCallRecording();
					}}
					onpointerleave={() => stopCallRecording()}
					onpointercancel={() => stopCallRecording()}
				>
					{talkRecording ? '🎤 正在听……松开说话' : '🎤 按住说话'}
				</button>
				<p class="call-status">{callStatus}</p>
			</div>

			<div class="choices" role="group" aria-label="请选择">
				{#each currentChoices as choice, idx}
					<button
						type="button"
						class="btn choice-btn"
						data-choice-id={choice.id}
						disabled={turnLoading}
						onclick={() => doPostTurn(choice.id, choice.label)}
					>
						{idx + 1}. {choice.label}
					</button>
				{/each}
			</div>
			{#if turnLoading}
				<p class="turn-hint">正在讲下一节……</p>
			{/if}
		</main>
	{/if}

	{#if screen === 'end'}
		<main class="screen">
			<div class="cover-emoji" aria-hidden="true">🌅</div>
			<h2>故事讲完啦！</h2>
			<section class="story-text" aria-live="polite">
				{#each endSentences as sentence}
					<p>{sentence}</p>
				{/each}
			</section>

			<div class="safety-box" role="note">
				<p class="safety-title">记住哦：</p>
				<p class="safety-line">遇到危险要大声喊大人，不一个人进山。</p>
				<p class="safety-line">小朋友不能喝酒。</p>
			</div>

			<button class="btn btn-primary btn-big" type="button" onclick={again}>🔁 再讲一遍</button>
		</main>
	{/if}

	<footer class="app-footer">
		<p>故事来源：《水浒传》景阳冈武松打虎 · 改编版 v0.2 · 随时可以说话插话，不想说话故事也会自己继续讲</p>
	</footer>
</div>

