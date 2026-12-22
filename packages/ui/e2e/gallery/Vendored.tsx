import { FileTextIcon, FolderIcon, InfoIcon, SearchIcon, TerminalIcon } from "lucide-react";
import { Heading, Stack } from "../../src/primitives";
import { Alert, AlertDescription, AlertTitle } from "../../src/components/ui/alert";
import {
  Attachment,
  AttachmentContent,
  AttachmentDescription,
  AttachmentMedia,
  AttachmentTitle,
} from "../../src/components/ui/attachment";
import { Badge } from "../../src/components/ui/badge";
import { Bubble, BubbleContent } from "../../src/components/ui/bubble";
import { Button } from "../../src/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "../../src/components/ui/card";
import { Checkbox } from "../../src/components/ui/checkbox";
import { CodeBlock, CodeBlockContent, CodeBlockHeader, CodeBlockTitle } from "../../src/components/ui/code-block";
import { Field, FieldDescription, FieldError, FieldLabel } from "../../src/components/ui/field";
import { Input } from "../../src/components/ui/input";
import { InputGroup, InputGroupAddon, InputGroupInput } from "../../src/components/ui/input-group";
import { Item, ItemContent, ItemDescription, ItemMedia, ItemTitle } from "../../src/components/ui/item";
import { Kbd } from "../../src/components/ui/kbd";
import { Marker, MarkerContent } from "../../src/components/ui/marker";
import { Progress, ProgressLabel, ProgressValue } from "../../src/components/ui/progress";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../../src/components/ui/select";
import { Switch } from "../../src/components/ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../../src/components/ui/tabs";
import { Trace, TraceDescription, TraceIcon, TraceLine, TraceTitle } from "../../src/components/ui/trace";
import { useHighlightedCode } from "../../src/hooks/use-highlighted-code";

const CODE = `// Reads one setting.
fn port(value: Option<u16>) -> u16 {
    value.unwrap_or(3311)
}
`;

function Highlighted() {
  return useHighlightedCode(CODE, "rust").map((line, index) => <div key={index}>{line}</div>);
}

/** The vendored sources later components wrap. */
export function Vendored() {
  return (
    <Stack gap={4}>
      <Heading level={2}>Vendored sources</Heading>
      <Stack direction="row" gap={2} align="center" wrap>
        <Button>Confirm</Button>
        <Button variant="secondary">Secondary</Button>
        <Button variant="outline">Outline</Button>
        <Button variant="ghost">Ghost</Button>
        <Button variant="destructive">Delete</Button>
        <Button variant="link">Link</Button>
        <Button size="icon" variant="outline" aria-label="Find">
          <SearchIcon />
        </Button>
        <Kbd>K</Kbd>
      </Stack>
      <Stack direction="row" gap={2} align="center" wrap>
        <Badge>Default</Badge>
        <Badge variant="secondary">Secondary</Badge>
        <Badge variant="outline">Outline</Badge>
        <Badge variant="destructive">Failed</Badge>
      </Stack>
      <Field>
        <FieldLabel htmlFor="port">Port</FieldLabel>
        <Input id="port" defaultValue="3311" />
        <FieldDescription>Used by the local service.</FieldDescription>
        <FieldError>This port is in use.</FieldError>
      </Field>
      <InputGroup>
        <InputGroupInput aria-label="Search files" placeholder="Search files" />
        <InputGroupAddon>
          <SearchIcon />
        </InputGroupAddon>
      </InputGroup>
      <Stack direction="row" gap={3} align="center" wrap>
        <Select defaultValue="local">
          <SelectTrigger aria-label="Runtime">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="local">Local</SelectItem>
            <SelectItem value="remote">Remote</SelectItem>
          </SelectContent>
        </Select>
        <Switch aria-label="Sync" defaultChecked />
        <Checkbox aria-label="Include hidden files" defaultChecked />
      </Stack>
      <Tabs defaultValue="output">
        <TabsList aria-label="Panels">
          <TabsTrigger value="output">Output</TabsTrigger>
          <TabsTrigger value="problems">Problems</TabsTrigger>
        </TabsList>
        <TabsContent value="output">No output yet.</TabsContent>
        <TabsContent value="problems">No problems found.</TabsContent>
      </Tabs>
      <Card>
        <CardHeader>
          <CardTitle>Workspace</CardTitle>
          <CardDescription>Files stay on this drive.</CardDescription>
        </CardHeader>
        <CardContent>
          <Item variant="outline">
            <ItemMedia variant="icon">
              <FolderIcon />
            </ItemMedia>
            <ItemContent>
              <ItemTitle>Website</ItemTitle>
              <ItemDescription>Edited today</ItemDescription>
            </ItemContent>
          </Item>
        </CardContent>
      </Card>
      <Alert>
        <InfoIcon />
        <AlertTitle>Update ready</AlertTitle>
        <AlertDescription>Restart to finish.</AlertDescription>
      </Alert>
      <Alert variant="destructive">
        <InfoIcon />
        <AlertTitle>Update failed</AlertTitle>
        <AlertDescription>The download was damaged.</AlertDescription>
      </Alert>
      <Progress value={40}>
        <ProgressLabel>Copying</ProgressLabel>
        <ProgressValue />
      </Progress>
      <Marker variant="separator">
        <MarkerContent>Checkpoint</MarkerContent>
      </Marker>
      <Trace>
        <TraceLine>
          <TraceIcon>
            <TerminalIcon />
          </TraceIcon>
          <TraceTitle>Ran bun test</TraceTitle>
          <TraceDescription>12 pass</TraceDescription>
        </TraceLine>
      </Trace>
      <Stack gap={2}>
        {(["default", "secondary", "muted", "tinted", "outline", "ghost", "destructive"] as const).map((variant) => (
          <Bubble key={variant} variant={variant}>
            <BubbleContent render={<button type="button" />}>Bubble, {variant}</BubbleContent>
          </Bubble>
        ))}
      </Stack>
      <Attachment>
        <AttachmentMedia>
          <FileTextIcon />
        </AttachmentMedia>
        <AttachmentContent>
          <AttachmentTitle>notes.md</AttachmentTitle>
          <AttachmentDescription>2 KB</AttachmentDescription>
        </AttachmentContent>
      </Attachment>
      <CodeBlock>
        <CodeBlockHeader>
          <CodeBlockTitle>port.rs</CodeBlockTitle>
        </CodeBlockHeader>
        <CodeBlockContent>
          <Highlighted />
        </CodeBlockContent>
      </CodeBlock>
    </Stack>
  );
}
