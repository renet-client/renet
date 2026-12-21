/*
 * The FFmpeg calls of DDNet's engine/client/video.cpp (CVideo), which is
 * mostly FFmpeg's doc/examples/muxing.c. The recorder's logic (timing,
 * threads, frame order, the audio timeline) is in lib.rs; this file keeps
 * the calls on FFmpeg's structs, whose layouts only the headers know.
 * The order of calls, options and error messages are video.cpp's.
 */
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/avutil.h>
#include <libavutil/opt.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* kind 0: "videorecorder/libav" with the libav level; kind 1: a
 * log_error("videorecorder", ...) of video.cpp */
typedef void (*rv_log_fn)(int kind, int level, const char *msg);
static rv_log_fn g_log;

static void rv_error(const char *fmt, ...)
{
	char buf[4096];
	va_list ap;
	va_start(ap, fmt);
	vsnprintf(buf, sizeof(buf), fmt, ap);
	va_end(ap);
	if(g_log)
		g_log(1, 0, buf);
}

static void rv_error_code(const char *what, int code)
{
	char err[AV_ERROR_MAX_STRING_SIZE];
	av_strerror(code, err, sizeof(err));
	rv_error("%s: %s", what, err);
}

static void av_log_callback(void *user, int level, const char *fmt, va_list ap)
{
	(void)user;
	/* LogLevel <= LEVEL_INFO */
	if(level > AV_LOG_INFO)
		return;
	char buf[4096];
	int len = vsnprintf(buf, sizeof(buf), fmt, ap);
	if(len > 0)
	{
		if(len >= (int)sizeof(buf))
			len = sizeof(buf) - 1;
		if(buf[len - 1] == '\n')
			buf[len - 1] = '\0';
		if(g_log)
			g_log(0, level, buf);
	}
}

/* CVideo::Init */
void rv_init(rv_log_fn log)
{
	g_log = log;
	av_log_set_callback(av_log_callback);
}

typedef struct
{
	AVStream *stream;
	AVCodecContext *ctx;
	AVFrame **frames;
	AVFrame **tmp_frames;
	struct SwsContext **sws;
	struct SwrContext **swr;
	int n;
} rv_stream;

typedef struct
{
	AVFormatContext *fmt;
	const AVOutputFormat *ofmt;
	AVDictionary *opt;
	const AVCodec *video_codec;
	const AVCodec *audio_codec;
	rv_stream video;
	rv_stream audio;
	int has_audio;
	int width;
	int height;
	int fps;
	int mixing_rate;
	int preset;
	int crf;
	int started;
} rv_video;

static const char *PRESETS[10] = {"ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow", "placebo"};

/* CVideo::AddStream */
static int add_stream(rv_video *v, rv_stream *s, const AVCodec **codec, enum AVCodecID id)
{
	*codec = avcodec_find_encoder(id);
	if(!*codec)
	{
		rv_error("Could not find encoder for codec '%s'", avcodec_get_name(id));
		return 0;
	}
	s->stream = avformat_new_stream(v->fmt, NULL);
	if(!s->stream)
	{
		rv_error("Could not allocate stream");
		return 0;
	}
	s->stream->id = v->fmt->nb_streams - 1;
	AVCodecContext *c = avcodec_alloc_context3(*codec);
	if(!c)
	{
		rv_error("Could not allocate encoding context");
		return 0;
	}
	s->ctx = c;

	switch((*codec)->type)
	{
	case AVMEDIA_TYPE_AUDIO:
	{
		const enum AVSampleFormat *fmts = NULL;
		const int *rates = NULL;
#if LIBAVCODEC_VERSION_INT >= AV_VERSION_INT(61, 13, 100)
		avcodec_get_supported_config(c, *codec, AV_CODEC_CONFIG_SAMPLE_FORMAT, 0, (const void **)&fmts, NULL);
		avcodec_get_supported_config(c, *codec, AV_CODEC_CONFIG_SAMPLE_RATE, 0, (const void **)&rates, NULL);
#else
		fmts = (*codec)->sample_fmts;
		rates = (*codec)->supported_samplerates;
#endif
		c->sample_fmt = fmts ? fmts[0] : AV_SAMPLE_FMT_FLTP;
		if(rates)
		{
			c->sample_rate = rates[0];
			for(int i = 0; rates[i]; i++)
			{
				if(rates[i] == v->mixing_rate)
				{
					c->sample_rate = v->mixing_rate;
					break;
				}
			}
		}
		else
		{
			c->sample_rate = v->mixing_rate;
		}
		c->bit_rate = c->sample_rate * 2 * 16;
		av_channel_layout_from_mask(&c->ch_layout, AV_CH_LAYOUT_STEREO);
		s->stream->time_base.num = 1;
		s->stream->time_base.den = c->sample_rate;
		break;
	}
	case AVMEDIA_TYPE_VIDEO:
		c->codec_id = id;
		c->bit_rate = 400000;
		c->width = v->width;
		c->height = v->height % 2 == 0 ? v->height : v->height - 1;
		s->stream->time_base.num = 1;
		s->stream->time_base.den = v->fps;
		c->time_base = s->stream->time_base;
		c->gop_size = 12;
		c->pix_fmt = AV_PIX_FMT_YUV420P;
		c->colorspace = AVCOL_SPC_BT709;
		if(c->codec_id == AV_CODEC_ID_MPEG2VIDEO)
			c->max_b_frames = 2;
		if(c->codec_id == AV_CODEC_ID_MPEG1VIDEO)
			c->mb_decision = 2;
		if(id == AV_CODEC_ID_H264)
		{
			int preset = v->preset;
			if(preset < 0 || preset >= 10)
				preset = 5;
			av_opt_set(c->priv_data, "preset", PRESETS[preset], 0);
			av_opt_set_int(c->priv_data, "crf", v->crf, 0);
		}
		break;
	default:
		break;
	}

	if(v->fmt->oformat->flags & AVFMT_GLOBALHEADER)
		c->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
	return 1;
}

/* CVideo::AllocPicture */
static AVFrame *alloc_picture(enum AVPixelFormat pix_fmt, int width, int height)
{
	AVFrame *p = av_frame_alloc();
	if(!p)
	{
		rv_error("Could not allocate video frame");
		return NULL;
	}
	p->format = pix_fmt;
	p->width = width;
	p->height = height;
	int r = av_frame_get_buffer(p, 32);
	if(r < 0)
	{
		rv_error_code("Could not allocate video frame buffer", r);
		return NULL;
	}
	return p;
}

/* CVideo::AllocAudioFrame */
static AVFrame *alloc_audio_frame(enum AVSampleFormat fmt, uint64_t layout, int rate, int nb)
{
	AVFrame *f = av_frame_alloc();
	if(!f)
	{
		rv_error("Could not allocate audio frame");
		return NULL;
	}
	f->format = fmt;
	av_channel_layout_from_mask(&f->ch_layout, layout);
	f->sample_rate = rate;
	f->nb_samples = nb;
	if(nb)
	{
		int r = av_frame_get_buffer(f, 0);
		if(r < 0)
		{
			rv_error_code("Could not allocate audio frame buffer", r);
			return NULL;
		}
	}
	return f;
}

/* CVideo::OpenVideo */
static int open_video(rv_video *v)
{
	AVCodecContext *c = v->video.ctx;
	AVDictionary *opts = NULL;
	av_dict_copy(&opts, v->opt, 0);
	int r = avcodec_open2(c, v->video_codec, &opts);
	av_dict_free(&opts);
	if(r < 0)
	{
		rv_error_code("Could not open video codec", r);
		return 0;
	}
	for(int i = 0; i < v->video.n; i++)
	{
		v->video.frames[i] = alloc_picture(c->pix_fmt, c->width, c->height);
		if(!v->video.frames[i])
			return 0;
	}
	if(c->pix_fmt != AV_PIX_FMT_YUV420P)
	{
		for(int i = 0; i < v->video.n; i++)
		{
			v->video.tmp_frames[i] = alloc_picture(AV_PIX_FMT_YUV420P, c->width, c->height);
			if(!v->video.tmp_frames[i])
				return 0;
		}
	}
	r = avcodec_parameters_from_context(v->video.stream->codecpar, c);
	if(r < 0)
	{
		rv_error_code("Could not copy video stream parameters", r);
		return 0;
	}
	return 1;
}

/* CVideo::OpenAudio */
static int open_audio(rv_video *v)
{
	AVCodecContext *c = v->audio.ctx;
	AVDictionary *opts = NULL;
	av_dict_copy(&opts, v->opt, 0);
	int r = avcodec_open2(c, v->audio_codec, &opts);
	av_dict_free(&opts);
	if(r < 0)
	{
		rv_error_code("Could not open audio codec", r);
		return 0;
	}
	int nb;
	if(c->codec->capabilities & AV_CODEC_CAP_VARIABLE_FRAME_SIZE)
		nb = 10000;
	else
		nb = c->frame_size;
	for(int i = 0; i < v->audio.n; i++)
	{
		v->audio.frames[i] = alloc_audio_frame(c->sample_fmt, c->ch_layout.u.mask, c->sample_rate, nb);
		if(!v->audio.frames[i])
			return 0;
		v->audio.tmp_frames[i] = alloc_audio_frame(AV_SAMPLE_FMT_S16, AV_CH_LAYOUT_STEREO, v->mixing_rate, nb);
		if(!v->audio.tmp_frames[i])
			return 0;
	}
	r = avcodec_parameters_from_context(v->audio.stream->codecpar, c);
	if(r < 0)
	{
		rv_error_code("Could not copy audio stream parameters", r);
		return 0;
	}
	for(int i = 0; i < v->audio.n; i++)
	{
		struct SwrContext *swr = swr_alloc();
		v->audio.swr[i] = swr;
		if(!swr)
		{
			rv_error("Could not allocate resampling context");
			return 0;
		}
		av_opt_set_chlayout(swr, "in_chlayout", &c->ch_layout, 0);
		if(av_opt_set_int(swr, "in_sample_rate", v->mixing_rate, 0) != 0)
		{
			rv_error("Could not set audio sample rate to %d", v->mixing_rate);
			return 0;
		}
		av_opt_set_sample_fmt(swr, "in_sample_fmt", AV_SAMPLE_FMT_S16, 0);
		av_opt_set_chlayout(swr, "out_chlayout", &c->ch_layout, 0);
		av_opt_set_int(swr, "out_sample_rate", c->sample_rate, 0);
		av_opt_set_sample_fmt(swr, "out_sample_fmt", c->sample_fmt, 0);
		r = swr_init(swr);
		if(r < 0)
		{
			rv_error_code("Could not initialize resampling context", r);
			return 0;
		}
	}
	return 1;
}

static void alloc_slots(rv_stream *s, int n)
{
	s->n = n;
	s->frames = calloc(n, sizeof(AVFrame *));
	s->tmp_frames = calloc(n, sizeof(AVFrame *));
	s->sws = calloc(n, sizeof(struct SwsContext *));
	s->swr = calloc(n, sizeof(struct SwrContext *));
}

/* The FFmpeg part of CVideo::Start. The recorder is always returned (to be
 * finished with rv_finish, like CVideo::Stop after a failed Start);
 * *ok tells whether it started. */
rv_video *rv_start(const char *path, int width, int height, int fps, int has_audio, int mixing_rate,
	int preset, int crf, int video_threads, int audio_threads, int *ok)
{
	*ok = 0;
	rv_video *v = calloc(1, sizeof(rv_video));
	v->width = width;
	v->height = height;
	v->fps = fps;
	v->has_audio = has_audio;
	v->mixing_rate = mixing_rate;
	v->preset = preset;
	v->crf = crf;
	alloc_slots(&v->video, video_threads);
	alloc_slots(&v->audio, audio_threads);

	int r = avformat_alloc_output_context2(&v->fmt, NULL, "mp4", path);
	if(r < 0 || !v->fmt)
	{
		rv_error_code("Could not create format context", r);
		return v;
	}
	v->ofmt = v->fmt->oformat;

	if(v->ofmt->video_codec != AV_CODEC_ID_NONE)
	{
		if(!add_stream(v, &v->video, &v->video_codec, v->ofmt->video_codec))
			return v;
	}
	else
	{
		rv_error("Could not determine default video stream codec");
		return v;
	}
	if(has_audio)
	{
		if(v->ofmt->audio_codec != AV_CODEC_ID_NONE)
		{
			if(!add_stream(v, &v->audio, &v->audio_codec, v->ofmt->audio_codec))
				return v;
		}
		else
		{
			rv_error("Could not determine default audio stream codec");
			return v;
		}
	}

	if(!open_video(v))
		return v;
	if(has_audio && !open_audio(v))
		return v;

	if(!(v->ofmt->flags & AVFMT_NOFILE))
	{
		r = avio_open(&v->fmt->pb, path, AVIO_FLAG_WRITE);
		if(r < 0)
		{
			char err[AV_ERROR_MAX_STRING_SIZE];
			av_strerror(r, err, sizeof(err));
			rv_error("Could not open file '%s': %s", path, err);
			return v;
		}
	}

	for(int i = 0; i < v->video.n; i++)
	{
		if(!v->video.sws[i])
		{
			v->video.sws[i] = sws_getCachedContext(v->video.sws[i],
				v->video.ctx->width, v->video.ctx->height, AV_PIX_FMT_RGBA,
				v->video.ctx->width, v->video.ctx->height, AV_PIX_FMT_YUV420P,
				SWS_FULL_CHR_H_INT | SWS_FULL_CHR_H_INP | SWS_ACCURATE_RND | SWS_BITEXACT, NULL, NULL, NULL);
			const int *coeffs = sws_getCoefficients(AVCOL_SPC_BT709);
			sws_setColorspaceDetails(v->video.sws[i], coeffs, 0, coeffs, 0, 0, 1 << 16, 1 << 16);
		}
	}

	r = avformat_write_header(v->fmt, &v->opt);
	if(r < 0)
	{
		rv_error_code("Could not write header", r);
		return v;
	}
	v->started = 1;
	*ok = 1;
	return v;
}

int rv_audio_sample_rate(rv_video *v)
{
	return v->audio.ctx ? v->audio.ctx->sample_rate : 0;
}

int rv_video_height(rv_video *v)
{
	return v->video.ctx ? v->video.ctx->height : 0;
}

/* The DstNbSamples of CVideo::NextAudioFrame */
int64_t rv_audio_dst_nb_samples(rv_video *v, int i)
{
	int sr = v->audio.ctx->sample_rate;
	return av_rescale_rnd(swr_get_delay(v->audio.swr[i], sr) + v->audio.frames[i]->nb_samples, sr, sr, AV_ROUND_UP);
}

/* CVideo::WriteFrame */
static void write_frame(rv_video *v, rv_stream *s, int i)
{
	AVPacket *pkt = av_packet_alloc();
	if(!pkt)
	{
		rv_error("Could not allocate packet");
		return;
	}
	pkt->data = NULL;
	pkt->size = 0;
	avcodec_send_frame(s->ctx, s->frames[i]);
	int r = 0;
	for(;;)
	{
		r = avcodec_receive_packet(s->ctx, pkt);
		if(!r)
		{
			av_packet_rescale_ts(pkt, s->ctx->time_base, s->stream->time_base);
			pkt->stream_index = s->stream->index;
			int w = av_interleaved_write_frame(v->fmt, pkt);
			if(w < 0)
				rv_error_code("Could not write video frame", w);
		}
		else
			break;
	}
	if(r && r != AVERROR(EAGAIN))
		rv_error_code("Could not encode video frame", r);
	av_packet_free(&pkt);
}

/* CVideo::FillVideoFrame */
void rv_video_fill(rv_video *v, int i, const uint8_t *rgba)
{
	const int in_line_size = 4 * v->video.ctx->width;
	sws_scale(v->video.sws[i], (const uint8_t *const *)&rgba, &in_line_size, 0,
		v->video.ctx->height, v->video.frames[i]->data, v->video.frames[i]->linesize);
}

/* The write under m_WriteLock in CVideo::RunVideoThread */
void rv_video_write(rv_video *v, int i)
{
	v->video.frames[i]->pts = v->video.ctx->frame_num;
	write_frame(v, &v->video, i);
}

/* CVideo::FillAudioFrame */
void rv_audio_fill(rv_video *v, int i, const int16_t *buffer)
{
	AVFrame *tmp = v->audio.tmp_frames[i];
	AVFrame *frame = v->audio.frames[i];
	int r = av_samples_fill_arrays(tmp->data, NULL, (const uint8_t *)buffer, 2, tmp->nb_samples, AV_SAMPLE_FMT_S16, 0);
	if(r < 0)
	{
		rv_error_code("Could not fill audio frame", r);
		return;
	}
	r = av_frame_make_writable(frame);
	if(r < 0)
	{
		rv_error_code("Could not make audio frame writable", r);
		return;
	}
	r = swr_convert(v->audio.swr[i], frame->data, frame->nb_samples, (const uint8_t **)tmp->data, tmp->nb_samples);
	if(r < 0)
	{
		rv_error_code("Could not convert audio frame", r);
		return;
	}
}

/* The write under m_WriteLock in CVideo::RunAudioThread */
void rv_audio_write(rv_video *v, int i, int64_t sample_count_start)
{
	AVRational src = {1, v->audio.ctx->sample_rate};
	v->audio.frames[i]->pts = av_rescale_q(sample_count_start, src, v->audio.ctx->time_base);
	write_frame(v, &v->audio, i);
}

/* CVideo::FinishFrames */
static void finish_frames(rv_video *v, rv_stream *s)
{
	if(!s->ctx || !avcodec_is_open(s->ctx))
		return;
	AVPacket *pkt = av_packet_alloc();
	if(!pkt)
	{
		rv_error("Could not allocate packet");
		return;
	}
	pkt->data = NULL;
	pkt->size = 0;
	avcodec_send_frame(s->ctx, NULL);
	int r = 0;
	for(;;)
	{
		r = avcodec_receive_packet(s->ctx, pkt);
		if(!r)
		{
			av_packet_rescale_ts(pkt, s->ctx->time_base, s->stream->time_base);
			pkt->stream_index = s->stream->index;
			int w = av_interleaved_write_frame(v->fmt, pkt);
			if(w < 0)
				rv_error_code("Could not write video frame", w);
		}
		else
			break;
	}
	if(r && r != AVERROR_EOF)
		rv_error_code("Could not finish recording", r);
	av_packet_free(&pkt);
}

/* CVideo::CloseStream */
static void close_stream(rv_stream *s)
{
	avcodec_free_context(&s->ctx);
	for(int i = 0; i < s->n; i++)
	{
		av_frame_free(&s->frames[i]);
		av_frame_free(&s->tmp_frames[i]);
		if(s->sws[i])
			sws_freeContext(s->sws[i]);
		swr_free(&s->swr[i]);
	}
	free(s->frames);
	free(s->tmp_frames);
	free(s->sws);
	free(s->swr);
	memset(s, 0, sizeof(*s));
}

/* The FFmpeg part of CVideo::Stop; frees the recorder. */
void rv_finish(rv_video *v)
{
	finish_frames(v, &v->video);
	if(v->has_audio)
		finish_frames(v, &v->audio);
	if(v->fmt && v->started)
		av_write_trailer(v->fmt);
	close_stream(&v->video);
	close_stream(&v->audio);
	if(v->fmt)
	{
		if(!(v->ofmt->flags & AVFMT_NOFILE))
			avio_closep(&v->fmt->pb);
		avformat_free_context(v->fmt);
	}
	av_dict_free(&v->opt);
	free(v);
}
