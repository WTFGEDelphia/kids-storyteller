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
		checkHealth,
		createSession,
		fetchAudioObjectUrl,
		getServerUrl,
		getSession,
		getStoredSessionId,
		getToken,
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

	// 语音（辅助）占位：与 Web 客户端同一规则，只高亮、不自动推进
	let voiceMsg = $state('');
	let voiceListening = $state(false);
	let voiceSupported = $state(false);
	let recognition = null;
	const SpeechRecognition =
		typeof window !== 'undefined'
			? window.SpeechRecognition || window.webkitSpeechRecognition
			: undefined;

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
			const data = await createSession(ageBand);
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

	async function doPostTurn(choiceId, choiceText) {
		if (!sessionId) return;
		currentChoices = [];
		turnLoading = true;
		voiceMsg = '';
		setVoiceButtonDefault();
		try {
			const data = await postTurn(sessionId, choiceId, choiceText);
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
		turnLoading = false;
		currentBeatId = data.beat_id || currentBeatId;
		currentChoices = Array.isArray(data.choices) ? data.choices : [];
		isFallback = !!data.fallback;

		if (data.is_end) {
			renderEnd(data);
			return;
		}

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
					const audio = new Audio(url);
					audio.play().catch(() => {
						/* 浏览器拦截自动播放时忽略，结尾无播放按钮 */
					});
				})
				.catch(() => {
					/* 录音加载失败时只看文字 */
				});
		}
	}

	// ============ 音频（带 Bearer 取 blob 再播放，绝不把 token 放 URL） ============
	async function setupAudio(audioUrl) {
		if (!audioEl) return;
		if (!audioUrl) {
			revokeAudioUrl();
			audioEl.removeAttribute('src');
			audioState = '本节没有录音，只看文字讲';
			playDisabled = true;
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
	}

	function onAudioPaused() {
		if (playLabel !== '🔊 再听一遍') playLabel = '🔊 播放';
	}

	// ============ 语音（辅助）：占位实现，不做完整 STT ============
	// 锁定决策：语音是辅助，主交互永远是按钮。语音只做一次识别，
	// 命中某个选项时高亮该选项、由孩子自己点按钮确认；
	// 听不清 / 没命中 / 置信度低时，直接提示点按钮，绝不猜、绝不自动推进。
	function setVoiceButtonDefault() {
		voiceSupported = !!SpeechRecognition;
	}

	function matchChoice(transcript) {
		const t = transcript.replace(/\s+/g, '');
		if (!t) return null;
		return (
			currentChoices.find((c) => {
				const label = String(c.label).replace(/\s+/g, '');
				return label && (label.includes(t) || t.includes(label));
			}) || null
		);
	}

	function toggleVoice() {
		if (!SpeechRecognition) return;
		if (voiceListening && recognition) {
			recognition.stop();
			return;
		}
		recognition = new SpeechRecognition();
		recognition.lang = 'zh-CN';
		recognition.interimResults = false;
		recognition.maxAlternatives = 1;
		voiceListening = true;
		voiceMsg = '正在听，请说出你的选择……';

		recognition.onresult = (event) => {
			const result = event.results[0][0];
			const transcript = result.transcript || '';
			const confidence = result.confidence;
			voiceListening = false;
			if (!transcript.trim() || (typeof confidence === 'number' && confidence < 0.5)) {
				voiceMsg = '没听清，请点下面的按钮选一个吧。';
				return;
			}
			const matched = matchChoice(transcript);
			if (matched) {
				voiceMsg = '你说的是：“' + transcript + '”→ 点下面高亮的按钮确认。';
				document.querySelectorAll('.choice-btn').forEach((btn) => {
					btn.classList.toggle('matched', btn.dataset.choiceId === matched.id);
				});
			} else {
				voiceMsg =
					'你说的是：“' + transcript + '”，没找到对应的选项，请点下面的按钮选一个吧。';
			}
		};
		recognition.onerror = () => {
			voiceListening = false;
			voiceMsg = '语音没听清，请点下面的按钮选一个吧。';
		};
		recognition.onend = () => {
			if (voiceListening) voiceListening = false;
		};
		try {
			recognition.start();
		} catch {
			voiceListening = false;
			voiceMsg = '语音启动失败，请点下面的按钮选一个吧。';
		}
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

	onMount(() => {
		refreshStoredSession();
		refreshTokenUi();
		refreshServerUi();
		setVoiceButtonDefault();
		doCheckHealth();
	});
</script>

<div class="app">
	<header class="app-header">
		<h1>🐯 武松打虎</h1>
		<p class="subtitle">儿童 AI 讲故事 · 《水浒传》景阳冈</p>
	</header>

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
					<span>{BEAT_TITLES[currentBeatId] || currentBeatId}</span>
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
				<audio
					bind:this={audioEl}
					preload="auto"
					onended={onAudioEnded}
					onpause={onAudioPaused}
				></audio>
				<span class="audio-state">{audioState}</span>
			</div>

			<div class="voice-row">
				<button
					class="btn btn-voice"
					type="button"
					disabled={!voiceSupported}
					onclick={toggleVoice}
				>
					{!voiceSupported
						? '🎤 此浏览器不支持语音'
						: voiceListening
							? '🎤 正在听……点一下停止'
							: '🎤 语音（辅助）'}
				</button>
				{#if voiceMsg}
					<p class="voice-result">{voiceMsg}</p>
				{/if}
			</div>
			<p class="voice-note">语音只是帮忙，点下面的按钮才是讲故事哦。</p>

			<div class="choices" role="group" aria-label="请选择">
				{#each currentChoices as choice, idx}
					<button
						type="button"
						class="btn choice-btn"
						data-choice-id={choice.id}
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
		<p>故事来源：《水浒传》景阳冈武松打虎 · 改编版 v0.2 · 语音为辅助，按钮为主</p>
	</footer>
</div>

