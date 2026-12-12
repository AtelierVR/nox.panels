Shader "Nox/Test/LogoEffect" {
    Properties {
        _MainTex ("Texture", 2D) = "white" {}
        _Speed ("Speed", Float) = 1
        _Threshold ("White Threshold", Range(0, 1)) = 0.6
        _Phase ("Phase", Float) = 0
    }

    SubShader {
        Tags { "RenderType" = "Transparent" "Queue" = "Transparent" "RenderPipeline" = "UniversalPipeline" }
        Blend SrcAlpha OneMinusSrcAlpha
        ZWrite Off
        ZTest Always
        Cull Off

        Pass {
            HLSLPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "Packages/com.unity.render-pipelines.universal/ShaderLibrary/Core.hlsl"

            TEXTURE2D(_MainTex);
            SAMPLER(sampler_MainTex);
            float4 _MainTex_ST;
            float _Speed;
            float _Threshold;
            float _Phase;

            struct Attributes {
                float4 positionOS : POSITION;
                float2 uv : TEXCOORD0;
            };

            struct Varyings {
                float4 positionHCS : SV_POSITION;
                float2 uv : TEXCOORD0;
            };

            Varyings vert(Attributes IN) {
                Varyings OUT;
                OUT.positionHCS = TransformObjectToHClip(IN.positionOS.xyz);
                OUT.uv = TRANSFORM_TEX(IN.uv, _MainTex);
                return OUT;
            }

            float3 Hue(float h) {
                float3 k = float3(1.0, 2.0 / 3.0, 1.0 / 3.0);
                float3 p = abs(frac(h + k) * 6.0 - 3.0);
                return saturate(p - 1.0);
            }

            half4 frag(Varyings IN) : SV_Target {
                half4 c = SAMPLE_TEXTURE2D(_MainTex, sampler_MainTex, IN.uv);
                float3 src = c.rgb;
                float lum = dot(src, float3(0.299, 0.587, 0.114));
                float mask = smoothstep(_Threshold, _Threshold + 0.3, lum);
                float hue = frac(IN.uv.x * 1.2 + IN.uv.y * 0.3 + _Phase * _Speed);
                float3 rgb = lerp(src, Hue(hue), mask);
                return half4(rgb, c.a);
            }
            ENDHLSL
        }
    }

    Fallback Off
}
