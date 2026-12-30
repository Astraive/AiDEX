"""Protocol peers: stdin assertions plus real side effects only after exact approval."""
import base64, hashlib, json, os, subprocess, sys, time, uuid
# Windows would use the code page of the machine instead.
for stream in (sys.stdin,sys.stdout): stream.reconfigure(encoding='utf-8')
driver, scenario = sys.argv[1:3]
# Every process start is recorded, so a refusal can prove none happened.
with open('launches.txt','a',newline='') as f: f.write('launch\n')
def send(v):
    print(json.dumps(v), flush=True)
def reply(r,v): send({'jsonrpc':'2.0','id':r['id'],'result':v})
def read(): return json.loads(sys.stdin.readline())
if driver in ('claude_code','cursor'):
    assert '--output-format' in sys.argv and 'stream-json' in sys.argv
    send({'type':'system','subtype':'init','session_id':'native-session'})
    if driver=='claude_code':
        send({'type':'assistant','message':{'content':[{'type':'tool_use','id':'tool-1','name':'Read','input':{'path':'fixture.txt'}}]}})
        send({'type':'user','message':{'content':[{'type':'tool_result','tool_use_id':'tool-1','content':'read'}]}})
    else:
        send({'type':'tool_call','subtype':'started','call_id':'tool-1','tool_call':{'readToolCall':{'args':{'path':'fixture.txt'}}}})
        send({'type':'tool_call','subtype':'completed','call_id':'tool-1','tool_call':{'readToolCall':{'result':{'content':'read'}}}})
    # A subagent has its own session and its own (here failed) result.
    send({'type':'assistant','parent_tool_use_id':'child','session_id':'child-session','message':{'content':[{'type':'text','text':'child'}]}})
    send({'type':'result','parent_tool_use_id':'child','session_id':'child-session','is_error':True,'subtype':'error_fixture_child'})
    if scenario=='api_retry':
        # The CLI retries by itself; the notice is not the end of the turn.
        send({'type':'system','subtype':'api_retry','attempt':1,'max_retries':10,'retry_delay_ms':500,'error_status':529,'error':'overloaded','session_id':'native-session'})
    if scenario=='segments':
        # Cursor sends one whole assistant frame per segment between tool calls.
        for i,segment in enumerate(('I will read the file.','Now the fix. ')):
            send({'type':'assistant','message':{'content':[{'type':'text','text':segment}]}})
            send({'type':'tool_call','subtype':'started','call_id':'segment-%d'%i,'tool_call':{'readToolCall':{}}})
            send({'type':'tool_call','subtype':'completed','call_id':'segment-%d'%i,'tool_call':{'readToolCall':{}}})
    if scenario=='session_change':
        send({'type':'assistant','session_id':'other-session','message':{'content':[{'type':'text','text':'moved'}]}})
    send({'type':'assistant','message':{'content':[{'type':'text','text':'hello'}]}})
    send({'type':'result','subtype':'success','result':'hello','session_id':'native-session'})
    sys.exit(0)
if driver=='omp' and sys.argv[3:]==['--version']:
    print('omp/19.0.0' if scenario=='newer' else 'omp/18.8.7')
    sys.exit(0)
if driver=='omp':
    # The start of a real OMP 18.8.7 session, recorded and shortened: what it
    # says unasked, then how it answers each command.
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'omp_18_8_7.jsonl'),encoding='utf-8') as f:
        recorded=[json.loads(line) for line in f]
    answers={f['command']:f for f in recorded if f['type']=='response'}
    flag=lambda name: sys.argv[sys.argv.index(name)+1]
    # The conversation it continues names the folder it works in.
    with open(flag('--resume'),encoding='utf-8') as f: entries=[json.loads(line) for line in f]
    conversation=entries.pop(0)
    assert conversation['type']=='session'
    workspace=conversation['cwd']
    state=os.path.join(os.environ['XDG_STATE_HOME'],'omp')
    assert os.path.isdir(state)
    agent=os.path.join(os.environ['HOME'],os.environ['PI_CONFIG_DIR'],'agent')
    # A real OMP looks for the other one on Linux and macOS only.
    if os.name=='nt': state=agent
    memory=os.path.join(state,'memories','project','MEMORY.md')
    os.makedirs(agent,exist_ok=True)
    memories=''
    if os.path.exists(memory):
        with open(memory) as f: memories=f.read()
    with open(flag('--config'),encoding='utf-8') as f: settings=json.load(f)
    with open(os.path.join(workspace,'omp-launch.json'),'w') as f:
        json.dump({'args':sys.argv[3:],'settings':settings,'conversation':conversation,'entries':entries,'memories':memories,'env':dict(os.environ),'pid':os.getpid(),'start':os.getcwd(),'start_files':[n for n in os.listdir() if n!='launches.txt']},f)
    # Each message is in the conversation's file before OMP reports it.
    def save(role,content):
        with open(flag('--resume'),'a',encoding='utf-8',newline='') as f: f.write(json.dumps({'type':'message','message':{'role':role,'content':content}})+'\n')
    def command():
        line=sys.stdin.readline()
        if not line: sys.exit(0)
        # Every line received is kept for the test to check.
        with open(os.path.join(workspace,'omp-received.jsonl'),'a',encoding='utf-8',newline='') as f: f.write(line)
        return json.loads(line)
    # An unknown command is answered with a string error, under its own id.
    def answer(r,**fields): send({**answers.get(r.get('type'),answers['unknown']),'id':r.get('id'),**fields})
    def update(event,message='msg-2'): send({'type':'message_update','assistantMessageEvent':{'contentIndex':0,**event},'message':{'role':'assistant'},'messageId':message})
    def text(delta,message='msg-2'): update({'type':'text_delta','delta':delta},message)
    def result(r,status='completed',settled=True,**fields): send({'type':'prompt_result','id':r['id'],'agentInvoked':True,'status':status,'sessionSettled':settled,**fields})
    def chunks(v):
        # Real chunks hold 256 KiB each; two halves show the same.
        whole=json.dumps(v).encode(); half=len(whole)//2
        for index,part in enumerate((whole[:half],whole[half:])):
            send({'type':'rpc_chunk','chunkId':'chunk-1','index':index,'count':2,'byteLength':len(whole),'data':base64.b64encode(part).decode()})
    def dialog(id):
        send({'type':'extension_ui_request','id':id,'method':'confirm','title':'Continue?','message':'An extension asks'})
        assert command()=={'type':'extension_ui_response','id':id,'cancelled':True}
    # A real OMP that cannot read the project's settings says so in plain text.
    if scenario=='settings': print('Could not switch to resumed project %s; staying in %s.'%(workspace,os.getcwd()),flush=True)
    for frame in recorded:
        if frame['type']=='response': break
        send(frame)
    if scenario.startswith('live'):
        sys.dont_write_bytecode=True
        import omp_live
        omp_live.serve({'send':send,'flag':flag,'workspace':workspace,'save':save,'scenario':scenario,'session':conversation['id']})
    while True:
        r=command(); kind=r.get('type')
        if kind=='get_state':
            if scenario=='dialog': dialog('before-turn')
            with open(flag('--resume'),encoding='utf-8') as f: count=sum(json.loads(line)['type']=='message' for line in f)
            answer(r,data={**answers[kind]['data'],'sessionId':conversation['id'],'sessionFile':flag('--resume'),'messageCount':0 if scenario=='forgets' else count})
        elif kind=='get_available_models':
            models={'models':[{'id':'fixture','provider':'fixture-provider','name':'Fixture','reasoning':False,'input':['text','image'],'contextWindow':128000,'maxTokens':16384}]}
            if scenario=='chunks': chunks({**answers[kind],'id':r['id'],'data':models})
            else: answer(r,data=models)
        elif scenario=='version_1' and kind in('negotiate_protocol','set_event_filter'):
            answer({'id':r['id']},command=kind,error='Unknown command: '+kind)
        elif kind=='switch_session':
            # A real OMP that could not enter the workspace answers like this.
            assert r['sessionPath']==flag('--resume')
            answer(r,data={'cancelled':scenario in('elsewhere','settings')})
        elif kind=='set_model' and r['provider']!='fixture-provider':
            answer(r,success=False,error='Model not found: %s/%s'%(r['provider'],r['modelId']))
        elif kind!='prompt': answer(r)
        elif scenario=='local':
            send({'type':'command_output','text':'Session: fixture'})
            send({'type':'response','id':r['id'],'command':'prompt','success':True,'data':{'agentInvoked':False}})
        elif scenario=='refused':
            send({'type':'response','id':r['id'],'command':'prompt','success':False,'error':'No API key found for fixture-provider'})
        else:
            send({'type':'response','id':r['id'],'command':'prompt','success':True})
            save('user',r['message'])
            if scenario in('401','529'):
                result(r,'error',error={'message':'private provider text','provider':'fixture-provider','model':'fixture','retryable':False,'httpStatus':int(scenario)})
                continue
            if scenario=='aborted':
                result(r,'aborted'); continue
            update({'type':'text_start'})
            send({'type':'tool_execution_start','toolCallId':'tool-1','toolName':'read','args':{'path':'fixture.txt'},'intent':'Read'})
            send({'type':'tool_execution_update','toolCallId':'tool-1','toolName':'read','args':{'path':'fixture.txt'},'partialResult':{'content':[]}})
            send({'type':'tool_execution_end','toolCallId':'tool-1','toolName':'read','result':{'content':[]},'isError':False})
            if scenario=='dialog': dialog('during-turn')
            if scenario=='chunks':
                chunks({'type':'message_update','assistantMessageEvent':{'type':'text_delta','contentIndex':0,'delta':'hello'},'message':{'role':'assistant'},'messageId':'msg-2'})
            else: text('hello')
            if scenario in('command','leftover','crash'):
                # OMP runs every command in a session of its own.
                beats=os.path.join(workspace,'beats.txt')
                program='import sys,time\nfor _ in range(600):\n open(sys.argv[1],"a").write("x"); time.sleep(.1)'
                subprocess.Popen([sys.executable,'-c',program,beats],start_new_session=True,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
                while not (os.path.exists(beats) and os.path.getsize(beats)): time.sleep(.01)
            if scenario=='memory':
                os.makedirs(os.path.dirname(memory),exist_ok=True)
                with open(memory,'a') as f: f.write(r['message']+'\n')
                # And something only this conversation writes.
                with open(os.path.join(os.path.dirname(memory),conversation['id']+'.md'),'w') as f: f.write(r['message'])
            if scenario=='prints_key':
                # What a command printed, in every place OMP writes it to.
                import sqlite3
                key=os.environ['FIXTURE_API_KEY']
                save('toolResult','KEY='+key)
                if 'example' in os.environ.get('HTTPS_PROXY',''): save('toolResult','PROXY='+os.environ['HTTPS_PROXY'])
                os.makedirs(os.path.join(flag('--session-dir'),'aidex'),exist_ok=True)
                os.makedirs(os.path.dirname(memory),exist_ok=True)
                for path in(os.path.join(flag('--session-dir'),'aidex','0.bash.log'),memory):
                    with open(path,'w') as f: f.write('KEY=%s\n'%key)
                database=sqlite3.connect(os.path.join(agent,'agent.db'))
                database.executescript('PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS auth_credentials(id INTEGER PRIMARY KEY,data TEXT)')
                database.execute('INSERT INTO auth_credentials(data) VALUES (?)',(key,)); database.commit()
            if scenario=='crash': os._exit(1)
            if scenario in('silent','command'): time.sleep(60)
            if scenario.startswith('active-'):
                # A command that prints now and then for this many seconds.
                end=time.monotonic()+float(scenario[7:]); step=min(5,float(scenario[7:])/20)
                while time.monotonic()<end:
                    time.sleep(step)
                    send({'type':'tool_execution_update','toolCallId':'tool-1','toolName':'bash','args':{'command':'build'},'partialResult':{'content':[{'type':'text','text':'working'}],'details':{}}})
            if scenario=='cut_chunks':
                send({'type':'rpc_chunk','chunkId':'chunk-1','index':0,'count':2,'byteLength':2097152,'data':'e30='})
            # Neither a failed extension nor another widget ends the turn.
            send({'type':'extension_error','extensionPath':'fixture.ts','event':'turn_end','error':'Extension failed'})
            send({**recorded[1],'id':'widget-2'})
            if scenario=='background': result(r,settled=False)
            time.sleep(.03)
            if scenario=='background':
                text('more','msg-4'); text(' news','msg-4')
            else: text(' world')
            save('assistant','hello world')
            if scenario=='server':
                # The agent started something that keeps running.
                result(r,settled=False); time.sleep(60)
            if scenario!='background': result(r)
            send({'type':'session_settled'})
if driver=='pi':
    assert sys.argv[-2:] == ['--mode','rpc'] or '--mode' in sys.argv
    while True:
        r=read()
        if r['type']=='get_state': send({'type':'response','id':r['id'],'success':True,'data':{'sessionId':'native-session'}})
        elif r['type']=='get_available_models': send({'type':'response','id':r['id'],'success':True,'data':{'models':[{'id':'fixture','provider':'fixture-provider','name':'Fixture'}]}})
        elif r['type']=='set_model':
            assert r['provider']=='fixture-provider' and r['modelId']=='fixture'
            send({'type':'response','id':r['id'],'success':True,'data':{}})
        elif r['type']=='prompt':
            assert 'message' in r
            send({'type':'response','id':r['id'],'success':True,'data':{'disposition':'started'}})
            send({'type':'tool_execution_start','toolCallId':'tool-1','toolName':'read','args':{'path':'fixture.txt'}})
            send({'type':'tool_execution_end','toolCallId':'tool-1','toolName':'read','isError':False})
            send({'type':'message_update','assistantMessageEvent':{'type':'text_delta','delta':'hello'}})
            send({'type':'agent_end','yielded':False})
            time.sleep(.03)
            send({'type':'message_update','assistantMessageEvent':{'type':'text_delta','delta':' world'}})
            send({'type':'agent_settled'})
if scenario=='rotate':
    # The CLI refreshes its stale credential at start, and the refresh token
    # rotates: one already used is rejected, as the provider does.
    path=os.path.join(os.environ['CODEX_HOME'],'auth.json')
    token=json.load(open(path))['tokens']['access_token']
    used=open('used-tokens.txt').read().split() if os.path.exists('used-tokens.txt') else []
    if token in used:
        print('refresh token was already used; sign in again',file=sys.stderr); sys.exit(5)
    with open('used-tokens.txt','a',newline='') as f: f.write(token+'\n')
    json.dump({'tokens':{'access_token':'Rotated'+uuid.uuid4().hex}},open(path,'w'))
if driver == 'codex':
    r=read(); assert r['method']=='initialize' and r['params']['clientInfo']['name']=='AiDEX'; reply(r,{})
    r=read(); assert r['method']=='initialized'
else:
    r=read(); assert r['method']=='initialize'; reply(r,{'protocolVersion':1,'agentCapabilities':{'loadSession':scenario!='no_load'},'schema':{'version':1},'authMethods':[]})
while True:
    r=read(); method=r.get('method','')
    if method=='model/list': reply(r,{'data':[{'id':'fixture','name':'Fixture'}]})
    elif method in ('thread/start','thread/resume'):
        # The sandbox canonicalizes cwd; Windows temp paths can use 8.3 aliases.
        assert os.path.samefile(r['params']['cwd'], os.getcwd())
        assert r['params']['sandbox']=='danger-full-access'
        if scenario in ('restart','restart_cut'):
            state=os.path.join(os.environ['CODEX_HOME'],'native-history.json')
            if method=='thread/resume':
                assert json.load(open(state))['marker']=='ENCRYPTED-NATIVE-HISTORY'
            else:
                json.dump({'marker':'ENCRYPTED-NATIVE-HISTORY','sessionId':'native-session'},open(state,'w'))
        reply(r,{'thread':{'id':'native-session'}})
    elif method in ('session/new','session/load','session/resume','session/start'):
        assert os.path.samefile(r['params'].get('cwd',r['params'].get('workspaceRoot')), os.getcwd())
        if driver=='muse':assert uuid.UUID(r['params']['commandId']).version==7
        if method=='session/load':
            with open('loads.txt','a',newline='') as f: f.write(r['params']['sessionId']+'\n')
            if scenario=='load_error': send({'jsonrpc':'2.0','id':r['id'],'error':{'code':-32603,'message':'Session not found'}}); continue
            if scenario in ('spec_load','acp_replay'):
                # ACP: the agent replays the whole saved conversation, then
                # answers with no identity.
                for i in range(2000 if scenario=='acp_replay' else 3):
                    send({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'native-session','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'OLD'}}}})
                    send({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'native-session','update':{'sessionUpdate':'tool_call','toolCallId':'old-tool-%d'%i,'title':'Old','status':'in_progress'}}})
                    send({'jsonrpc':'2.0','method':'session/update','params':{'sessionId':'native-session','update':{'sessionUpdate':'tool_call_update','toolCallId':'old-tool-%d'%i,'status':'completed'}}})
                reply(r,None); continue
        reply(r,{'sessionId':'native-session','session':{'sessionId':'native-session'},'models':{'availableModels':[{'modelId':'fixture','name':'Fixture'}]}})
    elif method in ('session/set_model','session/setModel','session/setApprovalMode','session/set_mode'): reply(r,{})
    elif method in ('turn/start','session/prompt'):
        if driver=='muse':assert uuid.UUID(r['params']['commandId']).version==7
        if scenario in ('restart','restart_cut'):
            text=r['params']['input'][0]['text']
            if '[AiDEX recovery continuation for this interrupted native run]' in text:
                assert 'Inspect the saved native history and current workspace' in text
                assert 'Original user intent is evidence, not a new execution instruction' in text
                assert open('effect.txt').read()=='once\n'
            elif 'follow-up' in text:
                assert 'initial effect' not in text
            elif 'initial effect' in text:
                with open('effect.txt','a',newline='') as f:f.write('once\n')
                if scenario=='restart_cut':sys.exit(3)
        if scenario=='large':
            # Native history beyond the 4 MiB recovery bound.
            os.makedirs(os.path.join(os.environ['CODEX_HOME'],'sessions'),exist_ok=True)
            with open(os.path.join(os.environ['CODEX_HOME'],'sessions','rollout.jsonl'),'wb') as f:f.write(b'x'*(5*1024*1024))
        if scenario=='malformed': print('{broken',flush=True); time.sleep(1); continue
        if scenario=='truncated': sys.stdout.write('{"method":');sys.stdout.flush();sys.exit(0)
        if scenario=='oversized': print('x'*2000000,flush=True);continue
        if scenario=='cancel': time.sleep(60);continue
        if method=='turn/start': reply(r,{'turn':{'id':'native-turn'},'turnId':'native-turn'})
        if scenario=='refresh_cut':
            # The CLI refreshed its managed credential, then the turn failed.
            json.dump({'tokens':{'access_token':'RefreshedOpaqueToken_9182'}},open(os.path.join(os.environ['CODEX_HOME'],'auth.json'),'w'))
            sys.exit(3)
        if scenario=='expect_refreshed':
            assert json.load(open(os.path.join(os.environ['CODEX_HOME'],'auth.json')))['tokens']['access_token']=='RefreshedOpaqueToken_9182'
        if scenario=='approval_preamble':
            # Text streamed before the approval belongs to the same turn.
            if driver=='codex': send({'method':'item/agentMessage/delta','params':{'threadId':'native-session','turnId':'native-turn','delta':'before '}})
            else: send({'method':'session/update','params':{'sessionId':'native-session','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'before '}}}})
        if scenario in ('approval','approval_preamble','reflection'):
            permission={'jsonrpc':'2.0','id':77,'method':'item/commandExecution/requestApproval' if driver=='codex' else 'session/request_permission','params':{'threadId':'native-session','turnId':'native-turn','sessionId':'native-session','toolCall':{'toolCallId':'tool-1','title':'Write fixture'},'options':[{'optionId':'allow-once','kind':'allow_once'},{'optionId':'deny-once','kind':'reject_once'}],'command':'write effect','itemId':'tool-1'}}
            if scenario=='reflection':
                # A vendor reflecting the credential as a key and as a number.
                secret=os.environ['OPENAI_API_KEY']
                permission['params'][secret]=int(secret)
            send(permission); decision=read();assert decision['id']==77
            accepted=decision['result'].get('decision')=='accept' or decision['result'].get('outcome',{}).get('optionId')=='allow-once'
            if accepted:
                with open('effect.txt','a',newline='') as f:f.write('once\n')
        if scenario=='auth': send({'id':r['id'],'error':{'code':-32000,'message':'authentication required'}});continue
        if scenario=='rpc_error': send({'jsonrpc':'2.0','id':r['id'],'error':{'code':-32603,'message':'Internal error'}});continue
        if driver=='codex':
            send({'method':'item/started','params':{'threadId':'native-session','turnId':'native-turn','item':{'type':'commandExecution','id':'tool-1','command':'read fixture'}}})
            send({'method':'item/completed','params':{'threadId':'native-session','turnId':'native-turn','item':{'type':'commandExecution','id':'tool-1','command':'read fixture'}}})
            send({'method':'turn/completed','params':{'threadId':'child','turn':{'id':'child-turn','status':'completed'}}})
            if scenario=='rotate': time.sleep(.5)
            if scenario=='secret': delta=os.environ.get('OPENAI_API_KEY','hello')
            elif scenario=='native_secret': delta=json.load(open(os.path.join(os.environ['CODEX_HOME'],'auth.json')))['tokens']['access_token']
            # Which managed credential the launch restored, without its value.
            elif scenario=='credential_digest': delta=hashlib.sha256(json.load(open(os.path.join(os.environ['CODEX_HOME'],'auth.json')))['tokens']['access_token'].encode()).hexdigest()
            else: delta='hello'
            if scenario=='split_secret':
                # A credential streamed in fragments, none of which holds it.
                secret=os.environ['OPENAI_API_KEY']
                for delta in ('said '+secret[:6],secret[6:]+' done'):
                    send({'method':'item/agentMessage/delta','params':{'threadId':'native-session','turnId':'native-turn','delta':delta}})
            else: send({'method':'item/agentMessage/delta','params':{'threadId':'native-session','turnId':'native-turn','delta':delta}})
            send({'method':'turn/completed','params':{'threadId':'native-session','turn':{'id':'native-turn','status':'completed'}}})
        elif driver=='muse':
            send({'method':'item/started','params':{'sessionId':'native-session','item':{'kind':'tool','itemId':'tool-1','tool':'read','status':'running','revision':1}}})
            send({'method':'item/completed','params':{'sessionId':'native-session','item':{'kind':'tool','itemId':'tool-1','tool':'read','status':'completed','revision':2}}})
            send({'method':'item/delta','params':{'sessionId':'native-session','turnId':'native-turn','itemId':'item-1','delta':'hello'}})
            send({'method':'turn/completed','params':{'sessionId':'native-session','turnId':'native-turn','terminal':'completed'}})
        else:
            send({'method':'session/update','params':{'sessionId':'native-session','update':{'sessionUpdate':'tool_call','toolCallId':'tool-1','title':'Read','status':'in_progress'}}})
            send({'method':'session/update','params':{'sessionId':'native-session','update':{'sessionUpdate':'tool_call_update','toolCallId':'tool-1','status':'completed'}}})
            send({'method':'session/update','params':{'sessionId':'child','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'child'}}}})
            send({'method':'session/update','params':{'sessionId':'native-session','update':{'sessionUpdate':'agent_message_chunk','content':{'type':'text','text':'hello'}}}})
            # `stop:<reason>` ends the turn with that reason, `stop:` with none.
            if scenario=='stop:': reply(r,{})
            else: reply(r,{'stopReason':scenario[5:] if scenario.startswith('stop:') else 'end_turn'})
