#version 450
#extension GL_ARB_separate_shader_objects : enable

layout(binding = 0) uniform sampler2D gTextureSampler;
layout(binding = 1) uniform sampler2D gColorLutSampler;

layout(push_constant) uniform SColorGradeFragPush {
	layout(offset = 32) vec4 gParams;
	layout(offset = 48) vec4 gWaves[4];
} gFragPush;

layout(location = 0) noperspective in vec2 texCoord;
layout(location = 1) noperspective in vec4 vertColor;

layout(location = 0) out vec4 FragClr;
void main()
{
	vec2 uv = texCoord;
	int waveCount = int(gFragPush.gParams.y + 0.5);
	float aspect = max(gFragPush.gParams.z, 0.1);
	float blurAmt = 0.0;
	vec2 blurDir = vec2(0.0);
	for(int i = 0; i < 4; ++i)
	{
		if(i >= waveCount)
			break;
		vec4 w = gFragPush.gWaves[i];
		vec2 diff = uv - w.xy;
		vec2 scaled = vec2(diff.x * aspect, diff.y);
		float dist = length(scaled);
		float ringW = max(w.z * 0.34, 0.014);
		float delta = dist - w.z;
		float band = exp(-(delta * delta) / (ringW * ringW));
		float ripple = cos(clamp(delta / ringW, -1.5, 1.5) * 1.5707963);
		float effect = band * max(ripple, 0.0);
		if(dist > 0.0005 && effect > 0.001)
		{
			vec2 n = scaled / dist;
			vec2 uvDir = vec2(n.x / aspect, n.y);
			uv -= uvDir * (effect * w.w);
			blurAmt += effect * (w.w * 0.35);
			blurDir += uvDir * effect;
		}
	}
	uv = clamp(uv, vec2(0.001), vec2(0.999));
	vec4 src = texture(gTextureSampler, uv);
	if(blurAmt > 0.0005)
	{
		vec2 bStep = normalize(blurDir + vec2(0.0001)) * blurAmt;
		vec2 pStep = vec2(-bStep.y, bStep.x) * 0.65;
		src.rgb = src.rgb * 0.32
			+ texture(gTextureSampler, clamp(uv + bStep, vec2(0.001), vec2(0.999))).rgb * 0.22
			+ texture(gTextureSampler, clamp(uv - bStep, vec2(0.001), vec2(0.999))).rgb * 0.22
			+ texture(gTextureSampler, clamp(uv + pStep, vec2(0.001), vec2(0.999))).rgb * 0.12
			+ texture(gTextureSampler, clamp(uv - pStep, vec2(0.001), vec2(0.999))).rgb * 0.12;
	}
	if(gFragPush.gParams.x > 0.5)
	{
		vec3 c = clamp(src.rgb, 0.0, 1.0);
		float rCoord = c.r * 31.0;
		float gCoord = c.g * 31.0;
		float bCoord = c.b * 31.0;
		float b0 = floor(bCoord);
		float b1 = min(b0 + 1.0, 31.0);
		float bFrac = bCoord - b0;
		float v = (gCoord + 0.5) / 32.0;
		float u0 = (b0 * 32.0 + rCoord + 0.5) / 1024.0;
		float u1 = (b1 * 32.0 + rCoord + 0.5) / 1024.0;
		vec3 s0 = texture(gColorLutSampler, vec2(u0, v)).rgb;
		vec3 s1 = texture(gColorLutSampler, vec2(u1, v)).rgb;
		src.rgb = mix(s0, s1, bFrac);
	}
	FragClr = src * vertColor;
}
