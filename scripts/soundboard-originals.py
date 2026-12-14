"""Build Dorham's short original reaction cues. No third-party samples."""
import hashlib, json, math, random, struct, uuid, wave
from pathlib import Path
from statistics import mean

# Each voice uses a different articulation, pitch motion and envelope.
# Events are onset in ms, frequency, duration in ms, optional end frequency.
packs = {
    'Team signals': [
        ('Ready', 'wood', [(0,540,125),(135,810,270)]),
        ('Go go go', 'brass', [(0,392,115),(155,392,115),(310,587,340)]),
        ('Hold up', 'reed', [(0,440,270),(315,440,230)]),
        ('Over here', 'whistle', [(0,820,170,1350),(190,1350,250,860)]),
        ('Regroup', 'marimba', [(0,660,270),(155,494,270),(310,330,430),(310,660,390)])],
    'Quick replies': [
        ('Yes', 'pluck', [(0,392,160),(105,523,350)]),
        ('Nope', 'buzz', [(0,240,135,194),(184,215,225,147)]),
        ('Really?', 'reed', [(0,350,230,285),(244,285,340,665)]),
        ('Thinking', 'wood', [(0,450,150),(290,450,150),(580,450,150)]),
        ('Oops', 'bubble', [(0,630,130,950),(157,595,335,163)])],
    'Celebrations': [
        ('Victory', 'brass', [(0,294,145),(160,370,145),(320,440,145),(480,587,610),(480,370,610)]),
        ('Level up', 'chip', [(i*76,f,160) for i,f in enumerate([262,330,392,523,659,784,1047])]),
        ('Jackpot', 'bell', [(0,710,400),(110,950,430),(264,1420,600),(264,950,600)]),
        ('Nice play', 'marimba', [(0,523,275),(112,659,315),(240,784,470),(240,392,470)]),
        ('Sparkles', 'glass', [(i*87,f,450) for i,f in enumerate([740,1175,988,1480,1319,1760])])],
    'Comedy': [
        ('Boing', 'spring', [(0,248,790,480)]),
        ('Slip', 'whistle', [(0,460,160,1190),(160,1190,465,170)]),
        ('Tiny violin', 'reed', [(0,587,345,554),(345,523,355,494),(690,466,550,440)]),
        ('Wobble', 'spring', [(0,512,370,148),(380,172,425,355)]),
        ('Wrong answer', 'buzz', [(0,152,545),(0,161,545)])],
    'Arcade': [
        ('Coin', 'chip', [(0,880,85),(85,1175,410)]),
        ('Portal', 'space', [(0,178,760,995),(130,205,690,1110)]),
        ('Power down', 'chip', [(i*108,f,115) for i,f in enumerate([698,523,392,294,196,131])]),
        ('Zap', 'space', [(0,1550,245,115),(290,1080,225,130)]),
        ('Extra life', 'pluck', [(i*122,f,300) for i,f in enumerate([440,659,554,880,659,1109])])],
    'Percussion': [
        ('Drum roll', 'snare', [(i*58,187,94) for i in range(14)]+[(840,144,375)]),
        ('Knock knock', 'wood', [(0,266,155),(198,262,175)]),
        ('Rimshot', 'snare', [(0,385,142),(190,420,145),(380,265,355)]),
        ('Heartbeat', 'kick', [(0,164,166,66),(175,122,155,60),(650,164,166,66),(825,122,155,60)]),
        ('Rain sticks', 'rain', [(i*53+(i*71)%39,820+(i*397)%1850,155) for i in range(20)])],
}
rate = 16000
def render(label, voice, notes):
    rng = random.Random(label)
    samples = [0.] * (16 * max(n[0]+n[2] for n in notes))
    for start, freq, duration, *end in notes:
        phase = 0
        noise = 0
        for i in range(duration*16):
            t, u = i/rate, i/(duration*16)
            f = freq + ((end[0] if end else freq)-freq)*u
            if voice=='spring':
                f *= 1+.51*math.sin(48*t)*math.exp(-3*t)
            if voice in ('reed','whistle'):
                f *= 1+.012*math.sin(37*t)
            phase += math.tau*f/rate
            def s(k): return math.sin(phase*k)
            noise = .45*noise + .55*rng.uniform(-1,1)
            x = s(1)
            if voice=='brass': x += .43*s(2)+.32*s(3)+.17*s(4)
            if voice=='wood': x += .55*s(1.62)+.3*s(3.12)+noise
            if voice=='reed': x += .36*s(3)+.13*s(5)
            if voice=='buzz': x += .72*s(2)+.49*s(4)+.26*s(7)
            if voice=='marimba': x += .54*s(4)*math.exp(-22*t)+.25*s(2)
            if voice=='pluck': x += .63*s(2)*math.exp(-16*t)+.2*s(3)
            if voice=='bell': x += .44*s(2.71)+.25*s(4.09)
            if voice=='glass': x += .26*s(2.02)
            if voice=='bubble': x += .23*s(2)
            if voice=='space': x = math.sin(phase+2.2*s(.52))
            if voice=='chip': x += s(3)/3+s(5)/5
            if voice=='snare': x = (.87*x+.5*s(1.72)+noise*.84 if label=="Rimshot" else .38*x+noise*2.7)
            if voice=='kick': x += .53*s(2)
            if voice=="rain": x = (.75*x+.19*s(1.6)+noise*.48) * (.5+.5*math.sin(3.14*start/950))
            decay = {'wood':7,'marimba':4,'glass':5,'bell':3,'pluck':4,'rain':6,'kick':4,'snare':4,'spring':2}.get(voice,.47)
            env = min(1,i/72,(duration*16-1-i)/240)*math.exp(-decay*u)
            samples[start*16+i] += x*env
    dc=mean(samples)
    samples=[(x-dc)*min(1,i/30,(len(samples)-1-i)/30) for i,x in enumerate(samples)]
    def rms(a): return math.sqrt(mean(x*x for x in a))
    level=min(.68/max(map(abs,samples)),.145/max(rms(samples[i:i+800]) for i in range(0,len(samples)-799,160)))
    pcm = [round(x*level*32767) for x in samples]
    return pcm, round(20*math.log10(rms(pcm)/32768),2)

root=Path(__file__).resolve().parents[1]/'apps/api-go/internal/backend/soundboard_defaults'
manifest=root/'manifest.json'
originals=[x for x in json.loads(manifest.read_text()) if x.get('generator')!='dorham-1']
for pack, clips in packs.items():
    for label, voice, notes in clips:
        key=label.lower().replace(' ','-').rstrip('?')
        name='cue-'+key+'.wav'
        pcm,db=render(label,voice,notes)
        assert pcm[0]==pcm[-1]==0 and max(map(abs,pcm))<22500 and -32<db<-14 and len(pcm)<rate*1.6
        with wave.open(str(root/name),'wb') as out:
            out.setparams((1,2,rate,0,'NONE','NONE'))
            out.writeframes(struct.pack('<%dh'%len(pcm),*pcm))
        data=(root/name).read_bytes()
        originals.append(dict(id=str(uuid.uuid5(uuid.NAMESPACE_URL,'https://dorhamapp.ir/cues/'+key)), file=name,label=label,pack=pack,access='free',generator='dorham-1',seconds=len(pcm)/rate,bytes=len(data),rmsDb=db,sha256=hashlib.sha256(data).hexdigest()))
assert len({x['sha256'] for x in originals})==len(originals)
manifest.write_text(json.dumps(originals,indent=2,ensure_ascii=False)+'\n',encoding='utf8')
