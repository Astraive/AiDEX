"""An OMP that takes commands while it works. The user's message says what the
agent does: `write PATH`, `twice PATH PATH` (two calls at once), `work` (a
command that runs until `go.txt` exists), `ask`, `select`, `confirm`, `input`,
`editor` (a dialog; it says what came back), `takes back` (a dialog OMP closes
itself), `rich` (everything it can report), `strange` (things nobody knows),
`fails` (the model gives no reply), `recovers` (nor does it at first), `images`
(it says how many it got, and how many bytes), `tells` (it shows the key it has
in all it does), `spells` (the same, in parts as a model writes it), or
anything else, which it answers. A message that starts with one of COMMANDS is a
command; `compact` is answered at once and runs until `go.txt` exists. What it
sends has the shape OMP 18.8.7 gives it.
Asked to go on with an interrupted run, it does what the user wanted then.
In the scenario `live-late` a message that comes while OMP says that nothing
runs is taken up a moment later. In `live-slow` it takes no message before
`go.txt` exists. In `live-old` it does not know what a later version added."""
import base64, json, os, queue, re, subprocess, sys, threading, time

EFFORTS={'fixture':['off','low','high'],'small':['off']}
READS={'fixture':['text','image'],'small':['text']}

# OMP does `context` and `compact` itself, `review` is a text it gives the agent,
# and `check` is a program.
COMMANDS=[
    {'name':'context','description':'Show context usage','source':'builtin'},
    {'name':'compact','aliases':['shorten'],'description':'Compact the conversation','input':{'hint':'[focus]'},'source':'builtin'},
    {'name':'jobs','description':'Show background jobs','subcommands':[{'name':'list'},{'name':'cancel'}],'source':'builtin'},
    {'name':'move','description':'Move the session to another directory','source':'builtin'},
    {'name':'model','description':'Show current model selection','source':'builtin'},
    {'name':'model:mine','description':'Shadowed by the builtin','source':'file'},
    {'name':'review','description':'Review the changes','input':{'hint':'arguments'},'source':'file'},
    {'name':'check','description':'Check the project','source':'custom'},
    {'name':'two words','source':'file'},
    {'description':'no name'},
]
# One question that takes several answers and one that takes one.
ASK=[
    {'id':'color','question':'Which colors?','options':[{'label':'Red','description':'Warm'},{'label':'Blue'}],'multi':True},
    {'id':'size','question':'Which size?','options':[{'label':'Small'},{'label':'Large'}],'recommended':1},
]
DIALOGS={
    'ask':{'questions':ASK},
    'select':{'title':'Pick one','options':['One','Two'],'optionDetails':[{'description':'The first'},{}]},
    'confirm':{'title':'Continue?','message':'An extension asks'},
    'input':{'title':'Your name','placeholder':'name'},
    'editor':{'title':'Edit this','prefill':'draft'},
}

class Aborted(Exception): pass

def serve(peer):
    send, flag, workspace, save = peer['send'], peer['flag'], peer['workspace'], peer['save']
    stubborn=peer['scenario']=='live-stubborn'
    late=peer['scenario']=='live-late'
    slow=peer['scenario']=='live-slow'
    missing=('steer','follow_up','set_model','set_thinking_level') if peer['scenario']=='live-old' else ()
    lines=queue.Queue()
    def reader():
        for line in sys.stdin: lines.put(line)
        os._exit(0)
    threading.Thread(target=reader,daemon=True).start()
    now={'steering':[],'followUp':[],'effort':'low','model':'fixture','busy':False,'compacting':False,'looks':0,'aborts':[],'turns':0,'todos':[]}
    decisions,unread={},[]
    calls,messages=iter(range(1,10**6)),iter(range(1,10**6))
    def respond(r,**fields): send({'type':'response','id':r['id'],'command':r['type'],'success':True,**fields})
    def model(): return {'id':now['model'],'contextWindow':128000,'input':READS[now['model']]}
    def waiting(): send({'type':'queue_update','steering':now['steering'],'followUp':now['followUp']})
    def handle(line):
        with open(os.path.join(workspace,'omp-received.jsonl'),'a',encoding='utf-8',newline='') as f: f.write(line)
        r=json.loads(line); kind=r['type']
        if kind=='prompt': return r
        if kind in missing:
            respond(r,success=False,error='Unknown command: '+kind); return None
        if kind=='extension_ui_response':
            assert r['id'] not in decisions,'answered twice'
            decisions[r['id']]=r
        elif kind in('steer','follow_up'):
            if slow and not os.path.exists(os.path.join(workspace,'go.txt')): unread.append(r)
            elif r['message'].startswith('/'): respond(r,success=False,error='Extension commands cannot be queued')
            else:
                now['steering' if kind=='steer' else 'followUp'].append(r['message'])
                waiting(); respond(r)
        elif kind=='abort_and_restore_queue': now['aborts'].append(r)
        elif kind=='get_state':
            now['looks']+=1
            with open(flag('--resume'),encoding='utf-8') as f: count=sum(json.loads(line)['type']=='message' for line in f)
            respond(r,data={'sessionId':peer['session'],'messageCount':count,'thinkingLevel':now['effort'],'isSettled':not now['busy'],'isStreaming':now['busy'],'isCompacting':now['compacting'],'model':model(),'todoPhases':now['todos'],'queuedMessages':{'steering':now['steering'],'followUp':now['followUp']}})
        elif kind=='switch_session': respond(r,data={'cancelled':False})
        elif kind=='get_available_thinking_levels': respond(r,data={'levels':EFFORTS[now['model']]})
        elif kind=='set_thinking_level':
            now['effort']=r['level']; respond(r)
        elif kind=='set_model':
            if r['modelId'] in EFFORTS:
                now['model']=r['modelId']; respond(r,data=model())
            else: respond(r,success=False,error='Model not found: '+r['modelId'])
        else: respond(r,data={})
        return None
    def pump():
        """Take what came in meanwhile."""
        while True:
            try: line=lines.get_nowait()
            except queue.Empty: break
            assert handle(line) is None,'a prompt during a turn'
        if unread and os.path.exists(os.path.join(workspace,'go.txt')):
            now['steering']+=[r['message'] for r in unread]
            waiting()
            for r in unread: respond(r)
            unread.clear()
        if now['aborts'] and not stubborn: raise Aborted
    def text(delta,message): send({'type':'message_update','assistantMessageEvent':{'type':'text_delta','contentIndex':0,'delta':delta},'message':{'role':'assistant'},'messageId':message})
    def start(tool,args):
        call='call-%d'%next(calls)
        send({'type':'tool_execution_start','toolCallId':call,'toolName':tool,'args':args})
        return call
    def end(call,tool,failed): send({'type':'tool_execution_end','toolCallId':call,'toolName':tool,'result':{'content':[]},'isError':failed})
    def allowed(tool,details):
        if flag('--approval-mode')!='always-ask': return True
        id='ui-%d'%next(calls)
        send({'type':'extension_ui_request','id':id,'method':'select','title':'Allow tool: %s\n%s'%(tool,details),'options':['Approve','Deny']})
        while id not in decisions:
            pump(); time.sleep(.005)
        return decisions[id].get('value')=='Approve'
    def write(call,path):
        ok=allowed('write','Path: '+path+'\nContent:\nx')
        if ok:
            with open(os.path.join(workspace,path),'a') as f: f.write('x')
        end(call,'write',not ok)
    def work():
        call=start('bash',{'command':'work'})
        program='import sys,time\nfor _ in range(600):\n open(sys.argv[1],"a").write("x"); time.sleep(.1)'
        beats=subprocess.Popen([sys.executable,'-c',program,os.path.join(workspace,'beats.txt')],start_new_session=True,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        try:
            while not os.path.exists(os.path.join(workspace,'go.txt')):
                pump(); time.sleep(.005)
        finally:
            beats.kill(); beats.wait()
        end(call,'bash',False)
    def ask(method,**fields):
        id='ui-%d'%next(calls)
        send({'type':'extension_ui_request','id':id,'method':method,**fields})
        return id
    def answered(id):
        while id not in decisions:
            pump(); time.sleep(.005)
        return decisions[id]
    def dialog(method,id):
        given=answered(ask(method,**DIALOGS[method]))
        # The agent does not go on without what it asked.
        if method=='ask' and given.get('cancelled'): raise Aborted
        text(json.dumps({k:v for k,v in given.items() if k not in('type','id')},sort_keys=True),id)
        save('assistant','answered')
    def rich(id):
        usage={'input':100,'output':20,'cacheRead':1000,'cacheWrite':0,'totalTokens':1120,'cost':{'total':0.0125}}
        def said(kind,**fields): send({'type':'message_update','assistantMessageEvent':{'type':kind,'contentIndex':0,**fields},'message':{'role':'assistant'},'messageId':id})
        for thought in(['First ','thought.'],['Second.']):
            said('thinking_start')
            for part in thought: said('thinking_delta',delta=part)
            said('thinking_end',content=''.join(thought))
        send({'type':'message_end','message':{'role':'user','content':'no usage'},'messageId':id})
        send({'type':'message_end','message':{'role':'assistant','content':[],'usage':usage},'messageId':id})
        def tool(name,args,progress,result,failed=False):
            call=start(name,args)
            for part in progress: send({'type':'tool_execution_update','toolCallId':call,'toolName':name,'args':args,'partialResult':part})
            send({'type':'tool_execution_end','toolCallId':call,'toolName':name,'result':result,'isError':failed})
        content=lambda *texts: {'content':[{'type':'text','text':t} for t in texts],'details':{}}
        tool('bash',{'command':'make'},[{'content':[],'details':{'terminalId':'t'}},content('one\n'),content('one\ntwo\n')],content('one\ntwo\n','exit 0'))
        tool('read',{'path':'no.txt'},[],content('File not found'),True)
        tool('look',{},[],{'content':[{'type':'image','data':'AAAA','mimeType':'image/png'}]})
        now['todos']=[{'name':'Build','tasks':[{'content':'Compile','status':'completed'},{'content':'Test','status':'in_progress'},{'content':'Ship','status':'blocked','blocker':'the key'}]}]
        tool('todo',{'op':'init'},[],{**content('Todos'),'details':{'op':'init','phases':now['todos'],'storage':'session'}})
        agent={'index':0,'agent':'explore','agentSource':'bundled'}
        progress=lambda **p: send({'type':'subagent_progress','payload':{**agent,'task':'Look around','progress':{**agent,'id':'0-Look','status':'running','description':'Look around','toolCount':1,'tokens':50,'recentTools':[],**p}}})
        send({'type':'subagent_lifecycle','payload':{**agent,'id':'0-Look','description':'Look around','status':'started'}})
        progress(currentTool='grep')
        progress(currentTool='grep',durationMs=9)
        progress(toolCount=2,tokens=90)
        send({'type':'subagent_lifecycle','payload':{**agent,'id':'0-Look','status':'aborted'}})
        send({'type':'auto_compaction_start','reason':'threshold','action':'context-full'})
        send({'type':'auto_compaction_end','action':'context-full','result':{},'aborted':False,'willRetry':False})
        send({'type':'auto_retry_start','attempt':1,'maxAttempts':3,'delayMs':1500,'errorMessage':'private text'})
        send({'type':'auto_retry_end','success':True,'attempt':1})
        send({'type':'retry_fallback_applied','from':'fixture-provider/fixture','to':'fixture-provider/small','role':'default','reason':'private text'})
        send({'type':'notice','level':'warning','message':'A setting is old','source':'config'})
        ask('notify',message='Saved',notifyType='info')
        now['effort']='high'; send({'type':'thinking_level_changed','thinkingLevel':'high'})
        send({'type':'message_end','message':{'role':'assistant','content':[],'usage':{**usage,'totalTokens':1300}},'messageId':id})
    def strange():
        send({'type':'somebody_invented_this','data':[1,2]})
        for kind in('tool_execution_start','tool_execution_update','tool_execution_end','message_update','message_end','subagent_lifecycle','subagent_progress','auto_compaction_end','auto_retry_start','retry_fallback_applied','notice','thinking_level_changed','available_commands_update','queue_update','config_update','extension_error','rpc_frame_error'):
            send({'type':kind})
            send({'type':kind,'payload':7,'message':'x','result':[],'commands':{},'steering':1,'assistantMessageEvent':'x','thinkingLevel':{}})
        send({'data':'no type'})
        send({'type':'extension_ui_request','id':'odd','method':7})
        send({'type':'extension_ui_request','id':'odd','method':'cancel','targetId':'nothing'})
        for method in('setStatus','setWidget','set_editor_text'): ask(method)
        # What nobody can show is closed, so that OMP does not wait for it.
        for id in(ask('hologram'),ask('ask',questions=[]),ask('select',title='None',options=[]),ask('confirm',title='x'*70000,message='')):
            assert answered(id)=={'type':'extension_ui_response','id':id,'cancelled':True}
    def act(message,id):
        interrupted=re.search('<saved-user-intent>(.*)</saved-user-intent>',message)
        words=(json.loads(interrupted[1]) if interrupted else message).split()
        if words[0]=='write': write(start('write',{'path':words[1],'content':'x'}),words[1])
        elif words[0]=='twice':
            both=[(start('write',{'path':path,'content':'x'}),path) for path in words[1:3]]
            for call,path in both: write(call,path)
        elif words[0]=='work': work()
        elif words[0]=='crash': os._exit(3)
        elif words[0] in DIALOGS: return dialog(words[0],id)
        elif words[0]=='takes':
            open_one=ask('ask',**DIALOGS['ask'])
            ask('cancel',targetId=open_one)
        elif words[0]=='rich': rich(id)
        elif words[0]=='strange': strange()
        elif words[0]=='tells':
            shown='the key is '+os.environ['FIXTURE_API_KEY']
            content={'content':[{'type':'text','text':shown}],'details':{}}
            send({'type':'message_update','assistantMessageEvent':{'type':'thinking_delta','contentIndex':0,'delta':shown},'message':{'role':'assistant'},'messageId':id})
            call=start('bash',{'command':shown})
            send({'type':'tool_execution_update','toolCallId':call,'toolName':'bash','args':{},'partialResult':content})
            send({'type':'tool_execution_end','toolCallId':call,'toolName':'bash','result':content,'isError':False})
            send({'type':'notice','level':'info','message':shown})
            text(shown,id)
        elif words[0]=='spells':
            key=os.environ['FIXTURE_API_KEY']
            parts=['it is ',key[:5],key[5:-2],key[-2:]+' and ',key[:4]]
            for part in parts: send({'type':'message_update','assistantMessageEvent':{'type':'thinking_delta','contentIndex':0,'delta':part},'message':{'role':'assistant'},'messageId':id})
            for part in parts: text(part,id)
            end(start('bash',{}),'bash',False)
            for part in parts: text(part,id)
            return save('assistant','spelled it')
        elif words[0]=='images':
            assert all(image['type']=='image' and image['mimeType']=='image/png' for image in now['images'])
            text('%s images, %s bytes'%(len(now['images']),[len(base64.b64decode(image['data'])) for image in now['images']]),id)
            return save('assistant','saw them')
        elif words[0] in('fails','recovers'):
            send({'type':'message_end','message':{'role':'assistant','content':[],'stopReason':'error','errorMessage':'private text','errorStatus':529},'messageId':id})
            if words[0]=='fails': return
            send({'type':'auto_retry_start','attempt':1,'maxAttempts':3,'delayMs':1,'errorMessage':'private text'})
            send({'type':'message_end','message':{'role':'assistant','content':[],'stopReason':'stop'},'messageId':id})
        text('did '+words[0],id)
        save('assistant','did '+words[0])
    def compact(r):
        """OMP does not call this work: it is settled and does not stream."""
        respond(r,data={'agentInvoked':False})
        now['compacting']=True
        try:
            while not os.path.exists(os.path.join(workspace,'go.txt')):
                pump(); time.sleep(.005)
            save('assistant','summary')
            now['compacting']=False
            # Someone looks between the end of the work and what it prints.
            looks=now['looks']
            while now['looks']==looks:
                pump(); time.sleep(.005)
            send({'type':'command_output','text':'Compaction complete.'})
        except Aborted:
            now['compacting']=False
            for abort in now['aborts']: respond(abort,data={'steering':[],'followUp':[]})
            now['aborts']=[]
    def turn(r):
        name=r and r['message'].startswith('/') and r['message'][1:].split()[0]
        # What OMP does itself is no part of the conversation.
        if name in('compact','shorten'): return compact(r)
        if name=='context':
            for part in('Context: 12%','of 128000'): send({'type':'command_output','text':part})
            return respond(r,data={'agentInvoked':False})
        now['busy']=True
        if r:
            respond(r)
            now['images']=r.get('images',[])
            # A conversation that starts names who said what.
            message=r['message'].split('user: ')[-1]
        else: message=(now['steering'] or now['followUp']).pop(0); waiting()
        status='completed'
        try:
            while message is not None:
                save('user',message)
                act(message,'msg-%d'%next(messages))
                pump()
                taken=now['steering'] or now['followUp']
                message=taken.pop(0) if taken else None
                if message is not None: waiting()
        except Aborted: status='aborted'
        now['turns']+=1
        left={name:[{'text':t} for t in now[name]] for name in('steering','followUp')}
        if status=='aborted':
            now['steering'],now['followUp']=[],[]
            if any(left.values()): waiting()
        now['busy']=False
        if r: send({'type':'prompt_result','id':r['id'],'agentInvoked':True,'status':status,'sessionSettled':True})
        send({'type':'session_settled'})
        for abort in now['aborts']: respond(abort,data=left)
        now['aborts']=[]
    send({'type':'available_commands_update','commands':COMMANDS})
    while True:
        line=lines.get()
        if late and now['turns']==1 and json.loads(line)['type']=='get_state':
            message=lines.get()
            handle(line)
            time.sleep(.3)
            line=message
        r=handle(line)
        for abort in now['aborts']: respond(abort,data={'steering':[],'followUp':[]})
        now['aborts']=[]
        if r is not None or now['steering'] or now['followUp']: turn(r)
